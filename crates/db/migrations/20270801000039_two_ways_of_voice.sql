-- What writes down what a person says and what reads the answers aloud are two choices, and who made none for the
-- first has what the administrators chose for everyone (ADR-0287).
ALTER TABLE voice_settings
    ADD COLUMN as_instance       boolean NOT NULL DEFAULT true,
    ADD COLUMN speak_mode        text NOT NULL DEFAULT 'system' CHECK (speak_mode IN ('system', 'local', 'provider')),
    ADD COLUMN speak_provider_id uuid REFERENCES model_providers(id) ON DELETE SET NULL;

-- One choice was both. The browser was what nobody had to choose.
UPDATE voice_settings
   SET as_instance = (mode = 'system'),
       speak_mode = mode,
       speak_provider_id = provider_id;

-- `bragnan_settings::Unit::capability` says the same.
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
        WHEN p_unit IN ('home_layout', 'instance_accent') OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;

-- As before, with what reads aloud.
CREATE OR REPLACE FUNCTION provider_sharing_impact(p_provider uuid)
RETURNS TABLE (people bigint, by_default bigint, workspaces bigint, voice bigint)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_can('models') THEN
        RAISE EXCEPTION 'your role does not let you see what a provider is used for' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY WITH routes AS (
        SELECT r.user_id, r.workspace_id FROM model_routes r
         WHERE r.tenant_id = app_tenant() AND r.provider_id = p_provider
        UNION ALL
        SELECT m.user_id, m.workspace_id FROM media_routes m
         WHERE m.tenant_id = app_tenant() AND m.provider_id = p_provider
    ) SELECT
        (SELECT count(DISTINCT r.user_id) FROM routes r JOIN users u ON u.id = r.user_id
          WHERE r.user_id <> app_user() AND u.disabled_at IS NULL),
        -- Same order as the choice made for a run: the shared default, else the oldest shared one.
        (SELECT count(*) FROM users u
          WHERE u.tenant_id = app_tenant() AND u.id <> app_user() AND u.disabled_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM model_providers o
                             WHERE o.owner_user_id = u.id AND o.enabled AND o.thinks)
            AND p_provider = (SELECT s.id FROM model_providers s
                               WHERE s.tenant_id = app_tenant() AND s.owner_user_id IS NULL AND s.enabled
                                 AND s.thinks
                               ORDER BY s.is_default DESC, s.created_at LIMIT 1)),
        (SELECT count(DISTINCT r.workspace_id) FROM routes r
          WHERE EXISTS (SELECT 1 FROM memberships m
                         WHERE m.workspace_id = r.workspace_id AND m.user_id <> app_user())),
        (SELECT count(*) FROM voice_settings v JOIN users u ON u.id = v.user_id
          WHERE v.tenant_id = app_tenant() AND ((v.mode = 'provider' AND v.provider_id = p_provider)
                 OR (v.speak_mode = 'provider' AND v.speak_provider_id = p_provider))
            AND v.user_id <> app_user() AND u.disabled_at IS NULL);
END $$;
