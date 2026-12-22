-- Filing requests under topics by themselves (ADR-0116).
-- What the person had on screen when they sent it, and whether they asked for a new topic: the router
-- weighs both, and neither decides alone.
ALTER TABLE runs ADD COLUMN near_context_id uuid REFERENCES contexts(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN new_topic boolean NOT NULL DEFAULT false;

-- Set by those who set the models: `bragnan_settings::Unit::capability` says the same.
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
                        'topics') THEN 'models'
        ELSE 'server' END
$$;
