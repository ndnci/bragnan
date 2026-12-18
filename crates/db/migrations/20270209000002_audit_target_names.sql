-- ADR-0073: the audit log names what an entry is about, for the instance's administrators.
-- Only names that are not a person's private content: an account's display name, a shared space's
-- name, a knowledge base document's file name, the space an invitation is for. Anything else, a
-- personal space or another tenant's row gives NULL, and so does a caller who is not an
-- instance administrator.
CREATE FUNCTION admin_audit_target_name(p_type text, p_id text)
RETURNS text LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_id uuid;
BEGIN
    IF p_type IS NULL OR p_id IS NULL OR NOT app_is_instance_admin() THEN
        RETURN NULL;
    END IF;
    IF p_id !~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN
        RETURN NULL;
    END IF;
    v_id := p_id::uuid;
    RETURN CASE p_type
        WHEN 'user' THEN
            (SELECT u.display_name FROM users u WHERE u.id = v_id AND u.tenant_id = app_tenant())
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
REVOKE ALL ON FUNCTION admin_audit_target_name(text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION admin_audit_target_name(text, text) TO bragnan_app;
