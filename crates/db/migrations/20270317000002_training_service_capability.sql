-- The services that train language models (ADR-0114) are set by those who set the other connected
-- services: `bragnan_settings::Unit::capability` says the same.
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp', 'nextcloud_talk', 'zalo', 'feishu', 'wecom',
                        'dingtalk', 'ntfy', 'gotify', 'pushover', 'webhooks', 'together',
                        'tuning_localai') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research') THEN 'models'
        ELSE 'server' END
$$;
