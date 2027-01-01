-- Inviting somebody who has an account here, without knowing their address (ADR-0302).

-- ── Who may find every account ──────────────────────────────────────────────────────────────

ALTER TABLE roles DROP CONSTRAINT roles_capabilities_known;
ALTER TABLE roles ADD CONSTRAINT roles_capabilities_known CHECK (capabilities <@ ARRAY[
    'owners', 'people', 'find_people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections',
    'server', 'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
    'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']);

CREATE OR REPLACE FUNCTION create_provided_roles(p_tenant uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    INSERT INTO roles (tenant_id, key, name, capabilities)
    SELECT p_tenant, r.key, r.name, r.capabilities
    FROM (VALUES
        ('owner', 'Owner', ARRAY[
            'owners', 'people', 'find_people', 'roles', 'audit', 'models', 'limits', 'features', 'apps',
            'connections', 'server',
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('administrator', 'Administrator', ARRAY[
            'people', 'find_people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('manager', 'Manager', ARRAY[
            'people', 'find_people', 'audit', 'limits',
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('member', 'Member', ARRAY[
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('restricted', 'Restricted member', ARRAY['ask', 'write']),
        ('guest', 'Guest', ARRAY[]::text[])
    ) AS r(key, name, capabilities)
$$;

-- Whoever looks after people already sees every account: their roles say so from now on, those of the instance too.
ALTER TABLE roles DISABLE TRIGGER roles_guard;
UPDATE roles SET capabilities = capabilities || ARRAY['find_people'] WHERE 'people' = ANY (capabilities);
ALTER TABLE roles ENABLE TRIGGER roles_guard;

-- ── Whom a person finds ─────────────────────────────────────────────────────────────────────

-- The accounts the person of this transaction may invite into `p_workspace` without their address. `p_scope` is the
-- setting of the instance: `invited`, `spaces`, `everyone` or `nobody`. Only for the functions below: it holds whole rows.
CREATE FUNCTION findable_people(p_workspace uuid, p_scope text) RETURNS SETOF users
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT u.* FROM users u
     WHERE u.tenant_id = app_tenant() AND u.id <> app_user() AND u.disabled_at IS NULL
       AND EXISTS (SELECT 1 FROM workspaces w
                    WHERE w.id = p_workspace AND w.tenant_id = app_tenant() AND w.kind <> 'personal')
       AND app_workspace_role(p_workspace) IN ('owner', 'admin')
       AND NOT EXISTS (SELECT 1 FROM memberships m WHERE m.workspace_id = p_workspace AND m.user_id = u.id)
       AND (
           app_can('people') OR app_can('find_people') OR p_scope = 'everyone'
           OR (p_scope IN ('invited', 'spaces') AND (
               EXISTS (SELECT 1 FROM invitations i WHERE i.accepted_by = u.id AND i.invited_by = app_user())
               OR EXISTS (SELECT 1 FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
                           WHERE m.user_id = u.id AND w.kind <> 'personal' AND w.created_by = app_user()
                             AND w.id = ANY (app_workspaces()))))
           OR (p_scope = 'spaces' AND EXISTS (
               SELECT 1 FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
                WHERE m.user_id = u.id AND w.kind <> 'personal' AND w.id = ANY (app_workspaces())))
       )
$$;
REVOKE ALL ON FUNCTION findable_people(uuid, text) FROM PUBLIC;

-- Ten of them, the newest first. By name, and by address for who already sees the addresses. Never the address in return.
CREATE FUNCTION app_find_people(p_workspace uuid, p_scope text, p_query text)
RETURNS TABLE (id uuid, display_name text, avatar_drawn text, picture_at timestamptz, invited boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT u.id, u.display_name, u.avatar_drawn, p.updated_at,
           EXISTS (SELECT 1 FROM invitations i WHERE i.workspace_id = p_workspace AND i.email = u.email
                      AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now())
      FROM findable_people(p_workspace, p_scope) u
      LEFT JOIN user_pictures p ON p.user_id = u.id
     WHERE p_query = '' OR strpos(lower(u.display_name), lower(p_query)) > 0
        OR (app_can('people') AND strpos(lower(u.email::text), lower(p_query)) > 0)
     ORDER BY u.created_at DESC, u.id LIMIT 10
$$;
REVOKE ALL ON FUNCTION app_find_people(uuid, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_find_people(uuid, text, text) TO bragnan_app;

-- One of them, to invite them: an account outside of what the person finds is not there.
CREATE FUNCTION app_found_person(p_workspace uuid, p_scope text, p_user uuid)
RETURNS TABLE (email text, display_name text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT u.email::text, u.display_name FROM findable_people(p_workspace, p_scope) u WHERE u.id = p_user
$$;
REVOKE ALL ON FUNCTION app_found_person(uuid, text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_found_person(uuid, text, uuid) TO bragnan_app;

-- Their picture, which is otherwise seen by who shares a space with them.
CREATE FUNCTION app_found_picture(p_workspace uuid, p_scope text, p_user uuid)
RETURNS TABLE (content_type text, bytes bytea)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT p.content_type, p.bytes FROM user_pictures p
     WHERE p.user_id = p_user AND EXISTS (SELECT 1 FROM findable_people(p_workspace, p_scope) u WHERE u.id = p_user)
$$;
REVOKE ALL ON FUNCTION app_found_picture(uuid, text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_found_picture(uuid, text, uuid) TO bragnan_app;

-- ── Their invitation ────────────────────────────────────────────────────────────────────────

-- Set when somebody was chosen by name: whoever invited them reads this name, and not their address.
ALTER TABLE invitations
    ADD COLUMN invitee_id uuid REFERENCES users(id) ON DELETE CASCADE,
    ADD COLUMN invitee_name text,
    ADD CONSTRAINT invitations_invitee_named CHECK ((invitee_id IS NULL) = (invitee_name IS NULL));

-- Who is told of an invitation that the person of this transaction just sent: the account with its address, if there is one.
CREATE FUNCTION app_invited_account(p_invitation uuid) RETURNS TABLE (id uuid, locale text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT u.id, u.locale FROM invitations i JOIN users u ON u.email = i.email AND u.tenant_id = i.tenant_id
     WHERE i.id = p_invitation AND i.tenant_id = app_tenant() AND i.invited_by = app_user() AND u.disabled_at IS NULL
       AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
$$;
REVOKE ALL ON FUNCTION app_invited_account(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_invited_account(uuid) TO bragnan_app;

-- `app_notify` tells only people of the same spaces. Somebody who is invited is not in this one yet: they are told of this
-- invitation, once, and of nothing else.
CREATE FUNCTION app_notify_invited(p_invitation uuid, p_title text, p_body text) RETURNS uuid
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    INSERT INTO notifications (id, tenant_id, user_id, kind, title, body, subject, priority, group_key, dedup_key)
    SELECT gen_random_uuid(), app_tenant(), a.id, 'space.invited', p_title, p_body,
           '{"kind": "settings", "id": "people"}', 'normal', 'space.invited:' || p_invitation,
           'space.invited:' || p_invitation
      FROM app_invited_account(p_invitation) a
    ON CONFLICT (user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING
    RETURNING id
$$;
REVOKE ALL ON FUNCTION app_notify_invited(uuid, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_notify_invited(uuid, text, text) TO bragnan_app;

-- Accepted, declined, cancelled or replaced by another: nothing waits for an answer any more, whoever decided.
CREATE FUNCTION invitation_answered() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    UPDATE notifications n
       SET settled = true, next_reminder_at = NULL,
           read_at = CASE WHEN n.read_at IS NULL AND coalesce(
                         (SELECT s.follow FROM notification_settings s WHERE s.user_id = n.user_id), true)
                     THEN now() ELSE n.read_at END
     WHERE n.dedup_key = 'space.invited:' || NEW.id;
    RETURN NULL;
END $$;
CREATE TRIGGER invitation_answered AFTER UPDATE ON invitations FOR EACH ROW
    WHEN ((NEW.accepted_at IS NOT NULL AND OLD.accepted_at IS NULL)
          OR (NEW.revoked_at IS NOT NULL AND OLD.revoked_at IS NULL))
    EXECUTE FUNCTION invitation_answered();

-- As before, and whoever is invited: the invitation comes up on their screen by itself. It reads the accounts, so it runs
-- with the rights of its owner.
CREATE OR REPLACE FUNCTION tell_of_invitation() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r record;
    v_invited uuid;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'people:p:' || r.invited_by);
    IF r.workspace_id IS NOT NULL THEN
        PERFORM pg_notify('bragnan_changes', 'people:s:' || r.workspace_id);
    END IF;
    SELECT u.id INTO v_invited FROM users u WHERE u.email = r.email AND u.tenant_id = r.tenant_id;
    IF v_invited IS NOT NULL THEN
        PERFORM pg_notify('bragnan_changes', 'people:p:' || v_invited);
    END IF;
    RETURN NULL;
END $$;

-- ── The setting ─────────────────────────────────────────────────────────────────────────────

CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp', 'nextcloud_talk', 'zalo', 'feishu', 'wecom',
                        'dingtalk', 'ntfy', 'gotify', 'pushover', 'webhooks', 'together',
                        'tuning_localai', 'traces', 'places') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research',
                        'topics', 'private_hours', 'private_listed', 'wake_phrase', 'thinking',
                        'go_on_alone', 'compaction', 'memory_by_itself', 'dictation') THEN 'models'
        WHEN p_unit IN ('home_layout', 'instance_accent', 'people_found') OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;
