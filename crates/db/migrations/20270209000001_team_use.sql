-- Bragnan for a team (ADR-0073): a knowledge base per shared space, deactivated accounts and the
-- audit log read by the instance's administrators.

-- ── Knowledge base ──────────────────────────────────────────────────────────
-- A document of a space's knowledge base: added and removed by the space's administrators, read
-- and searched by every member (and their assistants). It is always shared with its space.
ALTER TABLE sources ADD COLUMN knowledge boolean NOT NULL DEFAULT false;
ALTER TABLE sources ADD CONSTRAINT sources_knowledge_shared CHECK (NOT knowledge OR shared);
CREATE INDEX sources_knowledge_idx ON sources (workspace_id, created_at DESC) WHERE knowledge;

-- The same file twice is one document: per person for their own documents, per space for a
-- knowledge base (an administrator's own copy does not stand in for the space's).
DROP INDEX sources_hash_uq;
CREATE UNIQUE INDEX sources_hash_uq ON sources (user_id, content_hash) WHERE NOT knowledge;
CREATE UNIQUE INDEX sources_knowledge_hash_uq ON sources (workspace_id, content_hash) WHERE knowledge;

-- The administrators of the space manage its knowledge base, whoever added the document.
CREATE POLICY sources_knowledge_admin ON sources FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND knowledge AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
    WITH CHECK (tenant_id = app_tenant() AND knowledge AND shared
                AND app_workspace_role(workspace_id) IN ('owner', 'admin'));
-- ...and only they do: someone who added a document and is no longer an administrator of the
-- space cannot change or remove it any more.
CREATE POLICY sources_knowledge_update ON sources AS RESTRICTIVE FOR UPDATE TO bragnan_app
    USING (NOT knowledge OR app_workspace_role(workspace_id) IN ('owner', 'admin'));
CREATE POLICY sources_knowledge_delete ON sources AS RESTRICTIVE FOR DELETE TO bragnan_app
    USING (NOT knowledge OR app_workspace_role(workspace_id) IN ('owner', 'admin'));
-- A document is shared only with a space its owner belongs to, and a personal space has nobody
-- to share with. Documents "shared" in a personal space were shared with nobody (the bug this
-- fixes): they become private again, as they always were in practice.
UPDATE chunks SET shared = false
    WHERE shared AND workspace_id IN (SELECT id FROM workspaces WHERE kind = 'personal');
UPDATE embeddings SET shared = false
    WHERE shared AND target_kind = 'chunk'
      AND workspace_id IN (SELECT id FROM workspaces WHERE kind = 'personal');
UPDATE sources SET shared = false
    WHERE shared AND workspace_id IN (SELECT id FROM workspaces WHERE kind = 'personal');
CREATE POLICY sources_shared_in_a_team ON sources AS RESTRICTIVE FOR ALL TO bragnan_app
    USING (true)
    WITH CHECK (NOT shared OR EXISTS (
        SELECT 1 FROM workspaces w WHERE w.id = workspace_id AND w.kind <> 'personal'));

-- ── Accounts ────────────────────────────────────────────────────────────────
-- The accounts of the instance, for its administrators: who they are and whether they can sign
-- in, never what they keep.
CREATE FUNCTION admin_list_users()
RETURNS TABLE (id uuid, email text, display_name text, is_instance_admin boolean,
               disabled_at timestamptz, created_at timestamptz, last_seen_at timestamptz)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can list accounts' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY
        SELECT u.id, u.email::text, u.display_name, u.is_instance_admin, u.disabled_at, u.created_at,
               (SELECT max(s.last_seen_at) FROM sessions s WHERE s.user_id = u.id)
        FROM users u WHERE u.tenant_id = app_tenant()
        ORDER BY u.created_at, u.id;
END $$;
REVOKE ALL ON FUNCTION admin_list_users() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_list_users() TO bragnan_app;

-- Deactivates (sign-in refused, sessions, API tokens and share links revoked, data kept) or
-- reactivates an account. Returns the number of sessions and tokens revoked.
CREATE FUNCTION admin_set_user_active(p_user uuid, p_active boolean)
RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_admin boolean;
    v_disabled timestamptz;
    v_revoked integer := 0;
    n integer;
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can deactivate accounts' USING ERRCODE = '42501';
    END IF;
    SELECT is_instance_admin, disabled_at INTO v_admin, v_disabled
        FROM users WHERE id = p_user AND tenant_id = app_tenant() FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'no such account' USING ERRCODE = 'P0002';
    END IF;
    IF p_active THEN
        UPDATE users SET disabled_at = NULL, updated_at = now() WHERE id = p_user;
        RETURN 0;
    END IF;
    IF p_user = app_user() THEN
        RAISE EXCEPTION 'you cannot deactivate your own account' USING ERRCODE = '22023', HINT = 'self';
    END IF;
    IF v_admin AND v_disabled IS NULL AND NOT EXISTS (
        SELECT 1 FROM users WHERE tenant_id = app_tenant() AND is_instance_admin AND disabled_at IS NULL
          AND id <> p_user) THEN
        RAISE EXCEPTION 'the last administrator stays active' USING ERRCODE = '22023', HINT = 'last_admin';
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
    v_revoked := v_revoked + n;
    RETURN v_revoked;
END $$;
REVOKE ALL ON FUNCTION admin_set_user_active(uuid, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_set_user_active(uuid, boolean) TO bragnan_app;

-- ── Audit log ───────────────────────────────────────────────────────────────
-- The instance's administrators read the whole log of their tenant (members still read their own).
CREATE POLICY audit_read_admin ON audit_log FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin());
CREATE INDEX audit_log_tenant_id_idx ON audit_log (tenant_id, id DESC);
