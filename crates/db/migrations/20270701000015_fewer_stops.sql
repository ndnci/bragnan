-- Fewer stops at a limit (ADR-0223).

ALTER TABLE runs
    -- How many times it went on by itself at a limit of the instance, as its person lets it.
    ADD COLUMN went_on smallint NOT NULL DEFAULT 0 CHECK (went_on >= 0),
    -- The limits that stopped it, once each, whatever happened next: three requests stopped by the same one
    -- are worth a better setting.
    ADD COLUMN limits_met text[] NOT NULL DEFAULT '{}';
CREATE INDEX runs_limits_met_idx ON runs (user_id, created_at) WHERE limits_met <> '{}';

ALTER TABLE habit_answers DROP CONSTRAINT habit_answers_kind_check;
ALTER TABLE habit_answers ADD CONSTRAINT habit_answers_kind_check
    CHECK (kind IN ('approval', 'notification', 'limit'));

-- How many times a request may go on is set by those who set the models. `bragnan_settings::Unit::capability`
-- says the same.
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
                        'topics', 'private_hours', 'private_listed', 'wake_phrase', 'thinking', 'go_on_alone') THEN 'models'
        WHEN p_unit = 'home_layout' OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;
