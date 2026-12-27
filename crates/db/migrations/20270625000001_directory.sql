-- Company directories (ADR-0208): SAML sign-in, groups that give a role, and accounts a directory keeps by SCIM.

-- One sign-in by SAML: single use, ten minutes, tied to the browser that started it. The answer of the provider
-- comes from another site, without the cookie of that browser: what it said waits here, under a ticket, until the
-- browser itself comes for it. Only reachable on the system path.
CREATE TABLE saml_attempts (
    id            uuid PRIMARY KEY,
    -- What travels with the request, and comes back with the answer.
    state_hash    bytea NOT NULL UNIQUE CHECK (length(state_hash) = 32),
    binding_hash  bytea NOT NULL CHECK (length(binding_hash) = 32),
    -- The identifier the answer must name.
    request_id    text NOT NULL CHECK (length(request_id) BETWEEN 1 AND 200),
    -- Set when a signed-in person links their account; NULL for a sign-in.
    tenant_id     uuid REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid REFERENCES users(id) ON DELETE CASCADE,
    answered_at   timestamptz,
    ticket_hash   bytea UNIQUE CHECK (length(ticket_hash) = 32),
    person        jsonb,
    expires_at    timestamptz NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((tenant_id IS NULL) = (user_id IS NULL)),
    CHECK ((ticket_hash IS NULL) = (person IS NULL))
);
CREATE INDEX saml_attempts_expiry_idx ON saml_attempts (expires_at);
ALTER TABLE saml_attempts ENABLE ROW LEVEL SECURITY;
-- No policy for bragnan_app.

-- The role that a group of the directory gives. The first of the list that a person is in counts. Never the
-- role of owner: who runs the instance is not decided elsewhere.
CREATE TABLE group_roles (
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    name        citext NOT NULL CHECK (length(name) BETWEEN 1 AND 500),
    role_id     uuid NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    position    integer NOT NULL CHECK (position >= 0),
    PRIMARY KEY (tenant_id, name)
);
CREATE INDEX group_roles_role_idx ON group_roles (role_id);
ALTER TABLE group_roles ENABLE ROW LEVEL SECURITY;
CREATE POLICY group_roles_people ON group_roles FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can('people'));
GRANT SELECT ON group_roles TO bragnan_app;

-- Replaces the list, in its order. Adding a line and taking one away both decide what somebody may do: neither is
-- possible for a role that allows more than the one of who asks.
CREATE FUNCTION set_group_roles(p_names text[], p_roles uuid[]) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_role roles%ROWTYPE;
    v_id uuid;
BEGIN
    IF NOT app_can('people') THEN
        RAISE EXCEPTION 'this needs the "people" capability' USING ERRCODE = '42501';
    END IF;
    PERFORM 1 FROM tenants WHERE id = app_tenant() FOR NO KEY UPDATE;
    FOR v_id IN
        WITH new AS (SELECT n.name::citext AS name, n.role FROM unnest(p_names, p_roles) AS n(name, role)),
             old AS (SELECT name, role_id AS role FROM group_roles WHERE tenant_id = app_tenant())
        SELECT role FROM (SELECT * FROM new EXCEPT SELECT * FROM old) added
        UNION SELECT role FROM (SELECT * FROM old EXCEPT SELECT * FROM new) taken
    LOOP
        SELECT * INTO v_role FROM roles WHERE id = v_id AND tenant_id = app_tenant();
        IF NOT FOUND OR v_role.key IS NOT DISTINCT FROM 'owner' THEN
            RAISE EXCEPTION 'no such role' USING ERRCODE = '22023', DETAIL = 'no_role';
        END IF;
        IF NOT app_holds(v_role) THEN
            RAISE EXCEPTION 'this role allows more than yours' USING ERRCODE = '22023', DETAIL = 'role_above_yours';
        END IF;
    END LOOP;
    DELETE FROM group_roles WHERE tenant_id = app_tenant();
    INSERT INTO group_roles (tenant_id, name, role_id, position)
    SELECT app_tenant(), n.name, n.role, n.position - 1
      FROM unnest(p_names, p_roles) WITH ORDINALITY AS n(name, role, position);
END $$;
REVOKE ALL ON FUNCTION set_group_roles(text[], uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_group_roles(text[], uuid[]) TO bragnan_app;

-- Whether the role of a person came from a group: leaving the group then takes it back.
ALTER TABLE users ADD COLUMN role_by_group boolean NOT NULL DEFAULT false;

-- As before, and a role that somebody gives by hand is no longer the one of a group.
CREATE OR REPLACE FUNCTION admin_set_user_role(p_user uuid, p_role uuid) RETURNS void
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
    UPDATE users SET role_id = p_role, role_by_group = false, updated_at = now() WHERE id = p_user;
    PERFORM admin_revoke_invitations(p_user, p_role);
END $$;

-- The same for a group that a directory keeps here: the role is then remembered as the one of the group.
CREATE FUNCTION admin_set_user_role_by_group(p_user uuid, p_role uuid, p_by_group boolean) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    PERFORM admin_set_user_role(p_user, p_role);
    UPDATE users SET role_by_group = p_by_group WHERE id = p_user;
END $$;
CREATE FUNCTION directory_role_by_group(p_user uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((SELECT role_by_group FROM users
                      WHERE id = p_user AND tenant_id = app_tenant() AND app_can('people')), false)
$$;
REVOKE ALL ON FUNCTION directory_role_by_group(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION directory_role_by_group(uuid) TO bragnan_app;
REVOKE ALL ON FUNCTION admin_set_user_role_by_group(uuid, uuid, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_set_user_role_by_group(uuid, uuid, boolean) TO bragnan_app;

-- The groups a directory keeps here by SCIM, with who is in them.
CREATE TABLE directory_groups (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    name         citext NOT NULL CHECK (length(name) BETWEEN 1 AND 500),
    external_id  text CHECK (length(external_id) <= 500),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, name)
);
CREATE TABLE directory_group_members (
    group_id   uuid NOT NULL REFERENCES directory_groups(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
);
CREATE INDEX directory_group_members_user_idx ON directory_group_members (user_id);
-- An account a directory keeps by SCIM, under the name the directory gives it.
CREATE TABLE directory_accounts (
    user_id      uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- The directory made this account, which has no password: the first sign-in with its address is its own. An
    -- account that was there before is only linked as the settings of the sign-in say.
    made         boolean NOT NULL,
    -- What it signs in with there; often its address.
    user_name    citext NOT NULL CHECK (length(user_name) BETWEEN 1 AND 320),
    external_id  text CHECK (length(external_id) <= 500),
    -- The directory took the account away: it is deactivated here, with everything in it, and no longer shown to
    -- the directory. The same address given again brings it back.
    removed_at   timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_name)
);
-- The key a directory calls Bragnan with: one at a time, which opens its accounts and groups and nothing else. It
-- acts as the administrator who made it, and stops with their account or their right to change those of others.
CREATE TABLE directory_keys (
    tenant_id     uuid PRIMARY KEY REFERENCES tenants(id) ON DELETE CASCADE,
    key_hash      bytea NOT NULL UNIQUE CHECK (length(key_hash) = 32),
    hint          text NOT NULL CHECK (length(hint) BETWEEN 1 AND 20),
    created_by    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_used_at  timestamptz
);
DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['directory_groups', 'directory_group_members', 'directory_accounts', 'directory_keys'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('CREATE POLICY %I ON %I FOR ALL TO bragnan_app
            USING (tenant_id = app_tenant() AND app_can(''people''))
            WITH CHECK (tenant_id = app_tenant() AND app_can(''people''))', t || '_people', t);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON %I TO bragnan_app', t);
    END LOOP;
END $$;

-- The accounts as a directory sees them: all of them, so that it finds those that were there before it.
CREATE FUNCTION directory_list_accounts()
RETURNS TABLE (id uuid, user_name text, external_id text, email text, first_name text, last_name text,
               display_name text, active boolean, created_at timestamptz, updated_at timestamptz)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_can('people') THEN
        RAISE EXCEPTION 'listing accounts needs the "people" capability' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY
        SELECT u.id, coalesce(d.user_name, u.email)::text, d.external_id, u.email::text, u.first_name, u.last_name,
               u.display_name, u.disabled_at IS NULL, u.created_at, greatest(u.updated_at, d.updated_at)
          FROM users u LEFT JOIN directory_accounts d ON d.user_id = u.id
         WHERE u.tenant_id = app_tenant() AND (d.removed_at IS NULL OR u.disabled_at IS NULL)
         ORDER BY u.created_at, u.id;
END $$;
REVOKE ALL ON FUNCTION directory_list_accounts() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION directory_list_accounts() TO bragnan_app;

-- The name of an account that the directory made. People who had one before keep the name they chose.
CREATE FUNCTION directory_set_name(p_user uuid, p_first text, p_last text) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    PERFORM admin_lock_account(p_user);
    UPDATE users SET first_name = p_first, last_name = p_last, updated_at = now()
     WHERE id = p_user AND (first_name, last_name) IS DISTINCT FROM (p_first, p_last)
       AND EXISTS (SELECT 1 FROM directory_accounts d WHERE d.user_id = p_user AND d.made);
END $$;
REVOKE ALL ON FUNCTION directory_set_name(uuid, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION directory_set_name(uuid, text, text) TO bragnan_app;

-- Who an account a directory makes is, for who holds the key: nobody gives more than they have.
CREATE FUNCTION directory_can_make_accounts() RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT app_can('people') AND EXISTS (
        SELECT 1 FROM roles r WHERE r.id = provided_role(app_tenant(), 'member') AND app_holds(r))
$$;
REVOKE ALL ON FUNCTION directory_can_make_accounts() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION directory_can_make_accounts() TO bragnan_app;

-- Where a linked account is from: each way has its own card, and its own way of linking.
ALTER TABLE user_identities ADD COLUMN way text NOT NULL DEFAULT 'oidc' CHECK (way IN ('oidc', 'saml', 'ldap'));
