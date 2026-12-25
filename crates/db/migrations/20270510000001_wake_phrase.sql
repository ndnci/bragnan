-- The phrase that wakes Bragnan (ADR-0146): each person's own, and how it sounds when they say it, as the
-- engine that listens on their devices writes sounds. No recording: the sound never leaves the device.
-- Whether a device listens is chosen on that device, and kept there.
CREATE TABLE wake_phrases (
    user_id     uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    phrase      text NOT NULL CHECK (char_length(phrase) BETWEEN 4 AND 40),
    -- One line per way of saying it, and the model that heard them: another one writes other sounds.
    sounds      text[] NOT NULL CHECK (cardinality(sounds) BETWEEN 1 AND 8),
    model       text NOT NULL CHECK (char_length(model) BETWEEN 1 AND 60),
    sensitivity text NOT NULL DEFAULT 'normal' CHECK (sensitivity IN ('low', 'normal', 'high')),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE wake_phrases ENABLE ROW LEVEL SECURITY;
CREATE POLICY wake_phrases_own ON wake_phrases FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON wake_phrases TO bragnan_app;

-- Set by those who set the voice models: `bragnan_settings::Unit::capability` says the same.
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
                        'topics', 'private_hours', 'private_listed', 'wake_phrase') THEN 'models'
        ELSE 'server' END
$$;
