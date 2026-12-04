-- Creating a shared workspace must atomically add its creator as owner. Plain RLS cannot express
-- "insert the first owner membership", so this SECURITY DEFINER function does it for app_user() only.
CREATE FUNCTION create_shared_workspace(p_id uuid, p_kind workspace_kind, p_name text)
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_user uuid := app_user();
    v_tenant uuid := app_tenant();
BEGIN
    IF v_user IS NULL OR v_tenant IS NULL THEN
        RAISE EXCEPTION 'no request identity' USING ERRCODE = '42501';
    END IF;
    IF p_kind = 'personal' THEN
        RAISE EXCEPTION 'personal workspaces are created with the user' USING ERRCODE = '23514';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM users WHERE id = v_user AND tenant_id = v_tenant AND disabled_at IS NULL) THEN
        RAISE EXCEPTION 'unknown user' USING ERRCODE = '42501';
    END IF;
    INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES (p_id, v_tenant, p_kind, p_name, v_user);
    INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES (v_tenant, p_id, v_user, 'owner');
    RETURN p_id;
END $$;

REVOKE ALL ON FUNCTION create_shared_workspace(uuid, workspace_kind, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION create_shared_workspace(uuid, workspace_kind, text) TO bragnan_app;
