-- Roles (ADR-0096): what each person may do on this instance. A role is a list of capabilities
-- (the closed list is `bragnan_identity::roles::Capability`) and its limits. It replaces the
-- yes/no `users.is_instance_admin`: every function and policy that asked for it now asks for the
-- one capability it is about.

CREATE TABLE roles (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- Set for the roles Bragnan provides: nobody changes or deletes them.
    key          text CHECK (key IN ('owner', 'administrator', 'manager', 'member', 'restricted', 'guest')),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    description  text NOT NULL DEFAULT '' CHECK (char_length(description) <= 300),
    capabilities text[] NOT NULL DEFAULT '{}',
    -- What each person with the role may spend, in the currency of the instance.
    limit_micros bigint CHECK (limit_micros > 0),
    limit_period budget_period NOT NULL DEFAULT 'month' CHECK (limit_period <> 'total'),
    -- The most one request may cost, its helpers included.
    run_micros   bigint CHECK (run_micros > 0),
    -- How many requests may be in progress at once.
    runs_at_once smallint CHECK (runs_at_once BETWEEN 1 AND 50),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, key),
    CHECK (capabilities <@ ARRAY[
        'owners', 'people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
        'ask', 'write', 'automations', 'code', 'code_online', 'workshop', 'browser', 'media', 'connect',
        'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
    -- Only the provided owner role gives the right to make owners.
    CHECK (key IS NOT DISTINCT FROM 'owner' OR NOT ('owners' = ANY (capabilities)))
);
CREATE UNIQUE INDEX roles_name ON roles (tenant_id, lower(name));

-- The roles every instance starts with.
CREATE FUNCTION create_provided_roles(p_tenant uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    INSERT INTO roles (tenant_id, key, name, capabilities)
    SELECT p_tenant, r.key, r.name, r.capabilities
    FROM (VALUES
        ('owner', 'Owner', ARRAY[
            'owners', 'people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
            'ask', 'write', 'automations', 'code', 'code_online', 'workshop', 'browser', 'media', 'connect',
            'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('administrator', 'Administrator', ARRAY[
            'people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
            'ask', 'write', 'automations', 'code', 'code_online', 'workshop', 'browser', 'media', 'connect',
            'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('manager', 'Manager', ARRAY[
            'people', 'audit', 'limits',
            'ask', 'write', 'automations', 'code', 'code_online', 'workshop', 'browser', 'media', 'connect',
            'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('member', 'Member', ARRAY[
            'ask', 'write', 'automations', 'code', 'code_online', 'workshop', 'browser', 'media', 'connect',
            'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('restricted', 'Restricted member', ARRAY['ask', 'write']),
        ('guest', 'Guest', ARRAY[]::text[])
    ) AS r(key, name, capabilities)
$$;
REVOKE ALL ON FUNCTION create_provided_roles(uuid) FROM PUBLIC;
SELECT create_provided_roles(id) FROM tenants;

CREATE FUNCTION tenants_have_roles() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    PERFORM create_provided_roles(NEW.id);
    RETURN NULL;
END $$;
CREATE TRIGGER tenants_have_roles AFTER INSERT ON tenants
    FOR EACH ROW EXECUTE FUNCTION tenants_have_roles();

CREATE FUNCTION provided_role(p_tenant uuid, p_key text) RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT id FROM roles WHERE tenant_id = p_tenant AND key = p_key
$$;
REVOKE ALL ON FUNCTION provided_role(uuid, text) FROM PUBLIC;

-- The provided roles stay as they are, whoever asks (a migration that gives them a new capability
-- disables this trigger). Those of a deleted tenant go with it.
CREATE FUNCTION roles_guard() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF OLD.key IS NOT NULL AND EXISTS (SELECT 1 FROM tenants WHERE id = OLD.tenant_id) THEN
        RAISE EXCEPTION 'a provided role cannot be changed' USING ERRCODE = '42501';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    IF NEW.key IS NOT NULL OR NEW.tenant_id <> OLD.tenant_id THEN
        RAISE EXCEPTION 'a role cannot become a provided one' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER roles_guard BEFORE UPDATE OR DELETE ON roles
    FOR EACH ROW EXECUTE FUNCTION roles_guard();

-- ── The role of each account ────────────────────────────────────────────────────────────────

ALTER TABLE users ADD COLUMN role_id uuid;
UPDATE users u SET role_id = provided_role(u.tenant_id,
    CASE WHEN NOT u.is_instance_admin THEN 'member'
         -- The administrator who set the instance up owns it.
         WHEN u.id = (SELECT f.id FROM users f WHERE f.tenant_id = u.tenant_id AND f.is_instance_admin
                       ORDER BY f.disabled_at IS NOT NULL, f.created_at, f.id LIMIT 1) THEN 'owner'
         ELSE 'administrator' END);
ALTER TABLE users ALTER COLUMN role_id SET NOT NULL,
    ADD CONSTRAINT users_role_fk FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id);
CREATE INDEX users_role ON users (role_id);

-- An account made without a role is a member.
CREATE FUNCTION users_have_a_role() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    NEW.role_id := coalesce(NEW.role_id, provided_role(NEW.tenant_id, 'member'));
    RETURN NEW;
END $$;
CREATE TRIGGER users_have_a_role BEFORE INSERT ON users
    FOR EACH ROW EXECUTE FUNCTION users_have_a_role();

-- Whether the person of this transaction may do `p_capability`.
CREATE FUNCTION app_can(p_capability text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((SELECT p_capability = ANY (r.capabilities) FROM users u JOIN roles r ON r.id = u.role_id
                      WHERE u.id = app_user() AND u.tenant_id = app_tenant()), false)
$$;
REVOKE ALL ON FUNCTION app_can(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_can(text) TO bragnan_app;

-- The active accounts that may do `p_capability`: who is told about what needs them. For the
-- system only.
CREATE FUNCTION users_who_can(p_capability text)
RETURNS TABLE (tenant_id uuid, id uuid, locale text, created_at timestamptz)
LANGUAGE sql STABLE SET search_path = public AS $$
    SELECT u.tenant_id, u.id, u.locale, u.created_at FROM users u JOIN roles r ON r.id = u.role_id
     WHERE p_capability = ANY (r.capabilities) AND u.disabled_at IS NULL
$$;
REVOKE ALL ON FUNCTION users_who_can(text) FROM PUBLIC;

CREATE FUNCTION role_daily_micros(r roles) RETURNS numeric
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT r.limit_micros::numeric / CASE r.limit_period WHEN 'day' THEN 1 WHEN 'week' THEN 7 ELSE 30 END
$$;

-- Whether a role holds nothing more than the role of the person of this transaction: the only
-- roles they can give, take away, write or delete.
CREATE FUNCTION app_holds(r roles) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((
        SELECT r.tenant_id = m.tenant_id
           AND r.capabilities <@ m.capabilities
           AND (m.limit_micros IS NULL OR coalesce(role_daily_micros(r) <= role_daily_micros(m), false))
           AND (m.run_micros IS NULL OR coalesce(r.run_micros <= m.run_micros, false))
           AND (m.runs_at_once IS NULL OR coalesce(r.runs_at_once <= m.runs_at_once, false))
        FROM users u JOIN roles m ON m.id = u.role_id
        WHERE u.id = app_user() AND u.tenant_id = app_tenant()), false)
$$;
REVOKE ALL ON FUNCTION app_holds(roles) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_holds(roles), role_daily_micros(roles) TO bragnan_app;

CREATE FUNCTION app_role() RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT role_id FROM users WHERE id = app_user() AND tenant_id = app_tenant()
$$;
REVOKE ALL ON FUNCTION app_role() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_role() TO bragnan_app;

ALTER TABLE roles ENABLE ROW LEVEL SECURITY;
CREATE POLICY roles_read ON roles FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (id = app_role() OR app_can('people') OR app_can('roles')));
CREATE POLICY roles_add ON roles FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND key IS NULL AND app_can('roles') AND app_holds(roles));
-- One's own role is for someone else to change.
CREATE POLICY roles_change ON roles FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND key IS NULL AND app_can('roles') AND id <> app_role() AND app_holds(roles))
    WITH CHECK (tenant_id = app_tenant() AND key IS NULL AND app_can('roles') AND app_holds(roles));
CREATE POLICY roles_remove ON roles FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND key IS NULL AND app_can('roles') AND app_holds(roles));
GRANT SELECT, DELETE ON roles TO bragnan_app;
GRANT INSERT (id, tenant_id, name, description, capabilities, limit_micros, limit_period, run_micros, runs_at_once)
    ON roles TO bragnan_app;
GRANT UPDATE (name, description, capabilities, limit_micros, limit_period, run_micros, runs_at_once, updated_at)
    ON roles TO bragnan_app;

-- ── Invitations give a role ─────────────────────────────────────────────────────────────────

ALTER TABLE invitations ADD COLUMN role_id uuid REFERENCES roles(id) ON DELETE SET NULL;
UPDATE invitations SET role_id = provided_role(tenant_id, 'member');

-- The role of an account someone invites without choosing one: member, or their own when it
-- allows less.
CREATE FUNCTION app_default_role() RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT CASE WHEN app_holds(r) THEN r.id ELSE app_role() END
      FROM roles r WHERE r.tenant_id = app_tenant() AND r.key = 'member'
$$;
REVOKE ALL ON FUNCTION app_default_role() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_default_role() TO bragnan_app;

DROP POLICY invitations_insert ON invitations;
CREATE POLICY invitations_insert ON invitations FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND invited_by = app_user()
        AND (role_id = app_default_role()
             OR (app_can('people') AND EXISTS (SELECT 1 FROM roles r WHERE r.id = role_id AND app_holds(r)))));

-- A role someone has, or is about to have, stays.
CREATE FUNCTION roles_in_use() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM users WHERE role_id = OLD.id)
       OR EXISTS (SELECT 1 FROM invitations WHERE role_id = OLD.id AND accepted_at IS NULL
                     AND revoked_at IS NULL AND expires_at > now()) THEN
        IF EXISTS (SELECT 1 FROM tenants WHERE id = OLD.tenant_id) THEN
            RAISE EXCEPTION 'this role is in use' USING ERRCODE = '23503';
        END IF;
    END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER roles_in_use BEFORE DELETE ON roles
    FOR EACH ROW EXECUTE FUNCTION roles_in_use();

-- ── The accounts ────────────────────────────────────────────────────────────────────────────

DROP FUNCTION admin_list_users();
CREATE FUNCTION admin_list_users()
RETURNS TABLE (id uuid, email text, display_name text, role_id uuid, disabled_at timestamptz,
               created_at timestamptz, last_seen_at timestamptz, changeable boolean)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_can('people') THEN
        RAISE EXCEPTION 'listing accounts needs the "people" capability' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY
        SELECT u.id, u.email::text, u.display_name, u.role_id, u.disabled_at, u.created_at,
               (SELECT max(s.last_seen_at) FROM sessions s WHERE s.user_id = u.id),
               u.id <> app_user() AND app_holds(r)
        FROM users u JOIN roles r ON r.id = u.role_id WHERE u.tenant_id = app_tenant()
        ORDER BY u.created_at, u.id;
END $$;
REVOKE ALL ON FUNCTION admin_list_users() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_list_users() TO bragnan_app;

-- Who has each role, for the list of roles.
CREATE FUNCTION admin_role_people() RETURNS TABLE (role_id uuid, people bigint)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT (app_can('people') OR app_can('roles')) THEN
        RAISE EXCEPTION 'counting who has a role needs the "roles" capability' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT u.role_id, count(*) FROM users u WHERE u.tenant_id = app_tenant() GROUP BY u.role_id;
END $$;
REVOKE ALL ON FUNCTION admin_role_people() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_role_people() TO bragnan_app;

-- The account `p_user`, when the person of this transaction may change it.
CREATE FUNCTION admin_lock_account(p_user uuid) RETURNS users
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v users%ROWTYPE;
    v_role roles%ROWTYPE;
BEGIN
    IF NOT app_can('people') THEN
        RAISE EXCEPTION 'changing accounts needs the "people" capability' USING ERRCODE = '42501';
    END IF;
    -- Two owners cannot take each other's role at the same time.
    PERFORM 1 FROM tenants WHERE id = app_tenant() FOR NO KEY UPDATE;
    SELECT * INTO v FROM users WHERE id = p_user AND tenant_id = app_tenant() FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'no such account' USING ERRCODE = 'P0002';
    END IF;
    IF p_user = app_user() THEN
        RAISE EXCEPTION 'not your own account' USING ERRCODE = '22023', DETAIL = 'self';
    END IF;
    SELECT * INTO v_role FROM roles WHERE id = v.role_id;
    IF NOT app_holds(v_role) THEN
        RAISE EXCEPTION 'this person may do more than you' USING ERRCODE = '22023', DETAIL = 'above_you';
    END IF;
    RETURN v;
END $$;
REVOKE ALL ON FUNCTION admin_lock_account(uuid) FROM PUBLIC;

-- Ends what `p_user` sent and may not give any more. Returns how many invitations.
CREATE FUNCTION admin_revoke_invitations(p_user uuid, p_role uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    n integer;
BEGIN
    UPDATE invitations i SET revoked_at = now()
     WHERE i.invited_by = p_user AND i.accepted_at IS NULL AND i.revoked_at IS NULL
       AND (p_role IS NULL OR NOT EXISTS (
            SELECT 1 FROM roles given, roles theirs
             WHERE given.id = i.role_id AND theirs.id = p_role
               AND given.capabilities <@ theirs.capabilities
               AND (i.workspace_id IS NOT NULL OR 'people' = ANY (theirs.capabilities))));
    GET DIAGNOSTICS n = ROW_COUNT;
    RETURN n;
END $$;
REVOKE ALL ON FUNCTION admin_revoke_invitations(uuid, uuid) FROM PUBLIC;

-- Deactivates (sign-in refused, sessions, API tokens, share links and open invitations revoked,
-- data kept) or reactivates an account. Returns how many of them were revoked.
CREATE OR REPLACE FUNCTION admin_set_user_active(p_user uuid, p_active boolean) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_revoked integer := 0;
    n integer;
BEGIN
    PERFORM admin_lock_account(p_user);
    IF p_active THEN
        UPDATE users SET disabled_at = NULL, updated_at = now() WHERE id = p_user;
        RETURN 0;
    END IF;
    UPDATE users SET disabled_at = coalesce(disabled_at, now()), updated_at = now() WHERE id = p_user;
    UPDATE sessions SET revoked_at = now() WHERE user_id = p_user AND revoked_at IS NULL;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n;
    UPDATE api_tokens SET revoked_at = now() WHERE user_id = p_user AND revoked_at IS NULL;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n;
    UPDATE file_links SET revoked_at = now() WHERE created_by = p_user AND revoked_at IS NULL;
    GET DIAGNOSTICS n = ROW_COUNT;
    v_revoked := v_revoked + n + admin_revoke_invitations(p_user, NULL);
    RETURN v_revoked;
END $$;

-- Gives `p_user` the role `p_role`. An owner is only changed by another owner, and nobody changes
-- their own role, so an active owner always remains.
CREATE FUNCTION admin_set_user_role(p_user uuid, p_role uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_role roles%ROWTYPE;
BEGIN
    PERFORM admin_lock_account(p_user);
    SELECT * INTO v_role FROM roles WHERE id = p_role AND tenant_id = app_tenant();
    IF NOT FOUND THEN
        RAISE EXCEPTION 'no such role' USING ERRCODE = '22023', DETAIL = 'no_role';
    END IF;
    IF NOT app_holds(v_role) THEN
        RAISE EXCEPTION 'this role allows more than yours' USING ERRCODE = '22023', DETAIL = 'role_above_yours';
    END IF;
    UPDATE users SET role_id = p_role, updated_at = now() WHERE id = p_user;
    PERFORM admin_revoke_invitations(p_user, p_role);
END $$;
REVOKE ALL ON FUNCTION admin_set_user_role(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_set_user_role(uuid, uuid) TO bragnan_app;

-- ── What a person may spend ─────────────────────────────────────────────────────────────────

-- The limit of a person's role, as a budget of theirs.
CREATE FUNCTION role_budget(p_tenant uuid, p_user uuid, r roles) RETURNS budgets
LANGUAGE plpgsql STABLE SET search_path = public AS $$
DECLARE
    b budgets%ROWTYPE;
BEGIN
    b.id := r.id;
    b.tenant_id := p_tenant;
    b.scope := 'user';
    b.user_id := p_user;
    b.period := r.limit_period;
    b.limit_micros := r.limit_micros;
    RETURN b;
END $$;
REVOKE ALL ON FUNCTION role_budget(uuid, uuid, roles) FROM PUBLIC;

DROP FUNCTION budget_reserve(uuid, bigint, bigint);
-- `scope` is the one of the budget that stops the call, or `role` (the person's limit) or `request`
-- (the limit of one request).
CREATE FUNCTION budget_reserve(p_run uuid, p_micros bigint, p_tokens bigint)
RETURNS TABLE (reservation_id uuid, budget_id uuid, scope text, period text, limit_micros bigint,
               limit_tokens bigint, spent_micros bigint, spent_tokens bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r runs%ROWTYPE;
    b budgets%ROWTYPE;
    v_role roles%ROWTYPE;
    s record;
    v_root uuid;
    v_spent bigint;
BEGIN
    SELECT * INTO r FROM runs WHERE id = p_run AND tenant_id = app_tenant() AND user_id = app_user();
    IF NOT FOUND THEN
        RAISE EXCEPTION 'run not found' USING ERRCODE = '42501';
    END IF;
    DELETE FROM budget_reservations WHERE tenant_id = r.tenant_id AND expires_at <= now();
    SELECT ro.* INTO v_role FROM users u JOIN roles ro ON ro.id = u.role_id WHERE u.id = r.user_id;
    -- Serialize concurrent reservations against the same limits.
    IF v_role.limit_micros IS NOT NULL OR v_role.run_micros IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('bragnan.role_limit:' || r.user_id, 0));
    END IF;
    PERFORM 1 FROM budgets x WHERE x.id IN (SELECT y.id FROM budgets_for_run(r) y) ORDER BY x.id FOR UPDATE;
    FOR b IN SELECT * FROM budgets_for_run(r) LOOP
        CONTINUE WHEN NOT b.hard_stop;
        SELECT * INTO s FROM budget_spent(b);
        IF (b.limit_micros IS NOT NULL AND s.micros + p_micros > b.limit_micros)
           OR (b.limit_tokens IS NOT NULL AND s.tokens + p_tokens > b.limit_tokens) THEN
            RETURN QUERY SELECT NULL::uuid, b.id, b.scope::text, b.period::text, b.limit_micros, b.limit_tokens,
                                s.micros, s.tokens;
            RETURN;
        END IF;
    END LOOP;
    IF v_role.limit_micros IS NOT NULL THEN
        b := role_budget(r.tenant_id, r.user_id, v_role);
        SELECT * INTO s FROM budget_spent(b);
        IF s.micros + p_micros > v_role.limit_micros THEN
            RETURN QUERY SELECT NULL::uuid, v_role.id, 'role', v_role.limit_period::text, v_role.limit_micros,
                                NULL::bigint, s.micros, s.tokens;
            RETURN;
        END IF;
    END IF;
    IF v_role.run_micros IS NOT NULL THEN
        v_root := coalesce(r.parent_run_id, r.id);
        SELECT coalesce((SELECT sum(u.cost_micros) FROM usage_records u JOIN runs x ON x.id = u.run_id
                          WHERE x.id = v_root OR x.parent_run_id = v_root), 0)
             + coalesce((SELECT sum(h.micros) FROM budget_reservations h JOIN runs x ON x.id = h.run_id
                          WHERE x.id = v_root OR x.parent_run_id = v_root), 0)
          INTO v_spent;
        IF v_spent + p_micros > v_role.run_micros THEN
            RETURN QUERY SELECT NULL::uuid, v_role.id, 'request', 'total', v_role.run_micros, NULL::bigint,
                                v_spent, 0::bigint;
            RETURN;
        END IF;
    END IF;
    reservation_id := gen_random_uuid();
    INSERT INTO budget_reservations (id, tenant_id, workspace_id, user_id, agent_id, run_id, micros, tokens, expires_at)
    VALUES (reservation_id, r.tenant_id, r.workspace_id, r.user_id, r.agent_id, r.id, p_micros, p_tokens,
            now() + interval '15 minutes');
    RETURN QUERY SELECT reservation_id, NULL::uuid, NULL::text, NULL::text,
                        NULL::bigint, NULL::bigint, NULL::bigint, NULL::bigint;
END $$;
REVOKE ALL ON FUNCTION budget_reserve(uuid, bigint, bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION budget_reserve(uuid, bigint, bigint) TO bragnan_app;

-- What the person of this transaction spent and holds in the period of their role's limit.
CREATE FUNCTION my_role_spent() RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT s.micros FROM users u JOIN roles r ON r.id = u.role_id,
           LATERAL budget_spent(role_budget(u.tenant_id, u.id, r)) s
     WHERE u.id = app_user() AND u.tenant_id = app_tenant() AND r.limit_micros IS NOT NULL
$$;
REVOKE ALL ON FUNCTION my_role_spent() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION my_role_spent() TO bragnan_app;

-- ── Everything else that asked for an administrator ─────────────────────────────────────────

-- Apps someone who does not manage them added for everyone.
CREATE OR REPLACE FUNCTION app_member_apps() RETURNS integer
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT count(DISTINCT p.app_id)::integer
    FROM app_packages p JOIN users u ON u.id = p.added_by JOIN roles r ON r.id = u.role_id
    WHERE p.owner IS NULL AND p.source = 'registry'
      AND u.tenant_id = app_tenant() AND NOT ('apps' = ANY (r.capabilities))
$$;

-- The capability each setting of the instance needs: the same as `Unit::capability` in
-- `bragnan_settings::catalog` (a test compares them).
CREATE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning') THEN 'models'
        ELSE 'server' END
$$;

-- Names a role too, for the audit log.
CREATE OR REPLACE FUNCTION admin_audit_target_name(p_type text, p_id text) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_id uuid;
BEGIN
    IF p_type IS NULL OR p_id IS NULL OR NOT app_can('audit') THEN
        RETURN NULL;
    END IF;
    IF p_id !~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN
        RETURN NULL;
    END IF;
    v_id := p_id::uuid;
    RETURN CASE p_type
        WHEN 'user' THEN
            (SELECT u.display_name FROM users u WHERE u.id = v_id AND u.tenant_id = app_tenant())
        WHEN 'role' THEN
            (SELECT r.name FROM roles r WHERE r.id = v_id AND r.tenant_id = app_tenant())
        WHEN 'workspace' THEN
            (SELECT w.name FROM workspaces w
             WHERE w.id = v_id AND w.tenant_id = app_tenant() AND w.kind <> 'personal')
        WHEN 'knowledge_document' THEN
            (SELECT s.title FROM sources s
             WHERE s.id = v_id AND s.tenant_id = app_tenant() AND s.knowledge)
        WHEN 'invitation' THEN
            (SELECT i.workspace_name FROM invitations i WHERE i.id = v_id AND i.tenant_id = app_tenant())
        ELSE NULL
    END;
END $$;

-- A domain of the instance is also set on the platform it runs on.
ALTER POLICY platform_connections_admin ON platform_connections
    USING (tenant_id = app_tenant() AND (app_can('server') OR app_can('connections')))
    WITH CHECK (tenant_id = app_tenant() AND (app_can('server') OR app_can('connections')));

-- Providers of one's own are only there, and only used, while the role allows them.
ALTER POLICY model_providers_read ON model_providers
    USING (tenant_id = app_tenant()
           AND (owner_user_id IS NULL OR (owner_user_id = app_user() AND app_can('own_models'))));
ALTER POLICY model_providers_own_write ON model_providers
    USING (tenant_id = app_tenant() AND owner_user_id = app_user() AND app_can('own_models'))
    WITH CHECK (tenant_id = app_tenant() AND owner_user_id = app_user() AND NOT allow_private
                AND app_can('own_models'));

DO $$
DECLARE
    v record;
    v_needs jsonb := '{
        "app_user_id_by_email": "''people''",
        "budget_overview": "''limits''",
        "set_instance_currency": "''limits''",
        "performance_models_configured": "''models''",
        "provider_sharing_impact": "''models''",
        "set_code_on_performance": "''models''",
        "set_embedding_settings": "''models''",
        "set_model_choice": "''models''",
        "set_agents_halted": "''features''",
        "set_sandbox_features": "''features''",
        "set_sandbox_sites": "''features''",
        "set_app_install_policy": "''apps''",
        "set_app_publishers": "''apps''",
        "set_python_apps": "''apps''",
        "clear_instance_mail": "''connections''",
        "set_instance_mail": "''connections''",
        "set_relaynest_domain": "''connections''",
        "app_storage_migration_action": "''server''",
        "app_storage_migration_manifest": "''server''",
        "set_backup_settings": "''server''",
        "set_clamav_addr": "''server''",
        "set_update_checks": "''server''",
        "set_instance_options": "instance_option_capability(p_unit)"
    }';
    v_tables jsonb := '{
        "app_blocks": "apps", "app_packages": "apps", "app_registry_state": "apps", "app_requests": "apps",
        "registry_index": "apps", "registry_submissions": "apps",
        "audit_log": "audit",
        "budgets": "limits", "usage_daily": "limits", "usage_records": "limits",
        "drive_shares": "connections", "github_apps": "connections", "instance_domains": "connections",
        "feature_requests": "features",
        "invitations": "people",
        "model_prices": "models", "model_providers": "models",
        "storage_backends": "server", "storage_migrations": "server"
    }';
    v_sql text;
BEGIN
    FOR v IN SELECT p.oid, p.proname FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
              WHERE n.nspname = 'public' AND p.prosrc LIKE '%app_is_instance_admin()%' LOOP
        IF NOT v_needs ? v.proname THEN
            RAISE EXCEPTION 'no capability chosen for the function %', v.proname;
        END IF;
        v_sql := replace(pg_get_functiondef(v.oid), 'app_is_instance_admin()',
                         format('app_can(%s)', v_needs ->> v.proname));
        -- What a refusal says names the capability instead of a kind of person.
        v_sql := regexp_replace(v_sql, 'only instance administrators can', 'your role does not let you');
        EXECUTE v_sql;
    END LOOP;
    FOR v IN SELECT tablename, policyname, qual, with_check FROM pg_policies
              WHERE schemaname = 'public'
                AND (coalesce(qual, '') || coalesce(with_check, '')) LIKE '%app_is_instance_admin()%' LOOP
        IF NOT v_tables ? v.tablename THEN
            RAISE EXCEPTION 'no capability chosen for the policy % of %', v.policyname, v.tablename;
        END IF;
        v_sql := format('ALTER POLICY %I ON %I', v.policyname, v.tablename);
        IF v.qual IS NOT NULL THEN
            v_sql := v_sql || ' USING (' || v.qual || ')';
        END IF;
        IF v.with_check IS NOT NULL THEN
            v_sql := v_sql || ' WITH CHECK (' || v.with_check || ')';
        END IF;
        EXECUTE replace(v_sql, 'app_is_instance_admin()', format('app_can(%L)', v_tables ->> v.tablename));
    END LOOP;
END $$;

-- Nothing depends on it any more: this fails if a policy still does.
DROP FUNCTION app_is_instance_admin();
ALTER TABLE users DROP COLUMN is_instance_admin;

DO $$
DECLARE
    v_left text;
BEGIN
    SELECT string_agg(p.proname, ', ') INTO v_left FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
     WHERE n.nspname = 'public' AND p.prosrc LIKE '%is_instance_admin%';
    IF v_left IS NOT NULL THEN
        RAISE EXCEPTION 'still asking for an administrator: %', v_left;
    END IF;
END $$;
