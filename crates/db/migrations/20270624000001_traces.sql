-- What the traces sent to a tracking tool have reached (ADR-0207): one line while it is on, none while it is off, so
-- that turning it on sends what ends from then on and nothing of before.
CREATE TABLE trace_cursor (
    singleton    boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    finished_at  timestamptz NOT NULL DEFAULT now(),
    run_id       uuid NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000',
    -- One worker sends at a time; taken up by another when the one that held it is gone.
    busy_until   timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX runs_finished_idx ON runs (finished_at, id) WHERE finished_at IS NOT NULL;

-- `traces` is set by those who connect services: `bragnan_settings::Unit::capability` says the same.
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp', 'nextcloud_talk', 'zalo', 'feishu', 'wecom',
                        'dingtalk', 'ntfy', 'gotify', 'pushover', 'webhooks', 'together',
                        'tuning_localai', 'traces') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research',
                        'topics', 'private_hours', 'private_listed', 'wake_phrase', 'thinking') THEN 'models'
        WHEN p_unit = 'home_layout' OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;
