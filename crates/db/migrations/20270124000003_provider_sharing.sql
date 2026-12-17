-- What depends on a provider, before an administrator stops sharing it: counts only, since other
-- people's routes and voice settings are not readable across accounts (RLS).
--   people      other people whose own models name it
--   by_default  other people who use it because they have no provider of their own
--   workspaces  workspaces with other members whose models name it
--   voice       other people whose voice goes through it
CREATE FUNCTION provider_sharing_impact(p_provider uuid)
RETURNS TABLE (people bigint, by_default bigint, workspaces bigint, voice bigint)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can see what a provider is used for' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY SELECT
        (SELECT count(DISTINCT r.user_id) FROM model_routes r JOIN users u ON u.id = r.user_id
          WHERE r.tenant_id = app_tenant() AND r.provider_id = p_provider
            AND r.user_id <> app_user() AND u.disabled_at IS NULL),
        -- Same order as the choice made for a run: the shared default, else the oldest shared one.
        (SELECT count(*) FROM users u
          WHERE u.tenant_id = app_tenant() AND u.id <> app_user() AND u.disabled_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM model_providers o WHERE o.owner_user_id = u.id AND o.enabled)
            AND p_provider = (SELECT s.id FROM model_providers s
                               WHERE s.tenant_id = app_tenant() AND s.owner_user_id IS NULL AND s.enabled
                               ORDER BY s.is_default DESC, s.created_at LIMIT 1)),
        (SELECT count(DISTINCT r.workspace_id) FROM model_routes r
          WHERE r.tenant_id = app_tenant() AND r.provider_id = p_provider
            AND EXISTS (SELECT 1 FROM memberships m
                         WHERE m.workspace_id = r.workspace_id AND m.user_id <> app_user())),
        (SELECT count(*) FROM voice_settings v JOIN users u ON u.id = v.user_id
          WHERE v.tenant_id = app_tenant() AND v.provider_id = p_provider AND v.mode = 'provider'
            AND v.user_id <> app_user() AND u.disabled_at IS NULL);
END $$;
REVOKE ALL ON FUNCTION provider_sharing_impact(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION provider_sharing_impact(uuid) TO bragnan_app;
