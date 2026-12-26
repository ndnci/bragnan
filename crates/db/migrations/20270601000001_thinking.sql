-- How much a request is asked to think (ADR-0170): what the person chose, `NULL` when the model does as it usually
-- does, and the model that could not follow it, for the details of the request.
ALTER TABLE runs
    ADD COLUMN thinking text CHECK (thinking IN ('quick', 'deep')),
    ADD COLUMN thinking_unheard text;

-- Whether people may choose it is set by those who set the models. `bragnan_settings::Unit::capability` says the same.
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp', 'nextcloud_talk', 'zalo', 'feishu', 'wecom',
                        'dingtalk', 'ntfy', 'gotify', 'pushover', 'webhooks', 'together',
                        'tuning_localai') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research',
                        'topics', 'private_hours', 'private_listed', 'wake_phrase', 'thinking') THEN 'models'
        WHEN p_unit = 'home_layout' OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;
