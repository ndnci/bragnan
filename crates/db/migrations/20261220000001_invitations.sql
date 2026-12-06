-- Invitations (B-012): bring a relative or colleague onto the instance and, optionally, into a
-- shared workspace with a role. The link carries a one-time token; only its SHA-256 is stored.
-- An existing account is never added to a workspace without accepting.

CREATE TABLE invitations (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    invited_by    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    email         citext NOT NULL CHECK (length(email) BETWEEN 3 AND 320),
    token_hash    bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    workspace_id  uuid,
    -- Names as they were when the invitation was sent: the invitee cannot see the workspace or
    -- the inviter before joining.
    workspace_name   text,
    invited_by_name  text NOT NULL,
    role          member_role NOT NULL DEFAULT 'member' CHECK (role <> 'owner'),
    expires_at    timestamptz NOT NULL,
    accepted_at   timestamptz,
    accepted_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    revoked_at    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX invitations_email_idx ON invitations (tenant_id, email) WHERE accepted_at IS NULL AND revoked_at IS NULL;
CREATE INDEX invitations_workspace_idx ON invitations (workspace_id);

ALTER TABLE invitations ENABLE ROW LEVEL SECURITY;
-- The inviter, instance administrators, the workspace's owners and admins, and the invited person
-- (by their email) see it.
CREATE POLICY invitations_read ON invitations FOR SELECT TO bragnan_app USING (
    tenant_id = app_tenant() AND (
        invited_by = app_user()
        OR app_is_instance_admin()
        OR (workspace_id IS NOT NULL AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
        OR email = (SELECT u.email FROM users u WHERE u.id = app_user())
    )
);
CREATE POLICY invitations_insert ON invitations FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND invited_by = app_user());
CREATE POLICY invitations_update ON invitations FOR UPDATE TO bragnan_app USING (
    tenant_id = app_tenant() AND (
        invited_by = app_user()
        OR app_is_instance_admin()
        OR (workspace_id IS NOT NULL AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
        OR email = (SELECT u.email FROM users u WHERE u.id = app_user())
    )
);
GRANT SELECT, INSERT, UPDATE ON invitations TO bragnan_app;

-- Whether an email already has an account in the caller's tenant. Only people who can invite
-- (instance administrators, owners and admins of a shared workspace) may ask, so nobody else can
-- probe which addresses have accounts.
CREATE FUNCTION app_user_id_by_email(p_email citext) RETURNS uuid
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT (app_is_instance_admin() OR EXISTS (
        SELECT 1 FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
        WHERE m.user_id = app_user() AND m.tenant_id = app_tenant()
          AND w.kind <> 'personal' AND m.role IN ('owner', 'admin')
    )) THEN
        RAISE EXCEPTION 'not allowed' USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN (SELECT id FROM users WHERE email = p_email AND tenant_id = app_tenant());
END $$;
REVOKE ALL ON FUNCTION app_user_id_by_email(citext) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_user_id_by_email(citext) TO bragnan_app;

-- Leave a shared workspace, or remove someone from it as an owner or admin. Personal workspaces
-- never change members here.
CREATE FUNCTION app_leave_or_remove_member(p_workspace uuid, p_user uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM workspaces WHERE id = p_workspace AND tenant_id = app_tenant() AND kind <> 'personal') THEN
        RAISE EXCEPTION 'not allowed' USING ERRCODE = 'insufficient_privilege';
    END IF;
    IF p_user <> app_user() AND coalesce(app_workspace_role(p_workspace)::text, '') NOT IN ('owner', 'admin') THEN
        RAISE EXCEPTION 'not allowed' USING ERRCODE = 'insufficient_privilege';
    END IF;
    DELETE FROM memberships WHERE workspace_id = p_workspace AND user_id = p_user AND tenant_id = app_tenant();
END $$;
REVOKE ALL ON FUNCTION app_leave_or_remove_member(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_leave_or_remove_member(uuid, uuid) TO bragnan_app;
