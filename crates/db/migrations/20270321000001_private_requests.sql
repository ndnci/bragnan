-- Private requests (ADR-0118): a conversation that is deleted whole some time after its last message.

ALTER TABLE conversations
    -- `with_memory`: answered with what is known of the person, nothing is learned. `blank`: without it.
    ADD COLUMN private text CHECK (private IN ('with_memory', 'blank')),
    -- The person asked for it to go now: it goes as soon as nothing of it works any more.
    ADD COLUMN forget_at timestamptz,
    ADD CONSTRAINT conversations_forget_private CHECK (forget_at IS NULL OR private IS NOT NULL);

CREATE INDEX conversations_private_idx ON conversations (updated_at) WHERE private IS NOT NULL;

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
                        'topics', 'private_hours', 'private_listed') THEN 'models'
        ELSE 'server' END
$$;
