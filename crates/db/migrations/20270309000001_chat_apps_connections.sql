-- Chat apps that keep one connection open to their server (ADR-0104: Signal, IRC, XMPP).
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers', 'discord', 'slack', 'mattermost', 'rocket_chat',
                        'zulip', 'matrix', 'teams', 'google_chat', 'messenger', 'line', 'viber',
                        'sms', 'signal', 'irc', 'xmpp') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research') THEN 'models'
        ELSE 'server' END
$$;

-- What a worker sends through a connection another worker holds: an IRC server lets the bot's
-- nickname in once, so only the worker reading the chats writes to them. It sends these in order
-- within seconds; what is a day old is dropped. Read and written by the system role only.
CREATE TABLE chat_sends (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    channel     text NOT NULL CHECK (channel ~ '^[a-z][a-z_]{1,29}$'),
    recipient   text NOT NULL CHECK (length(recipient) BETWEEN 1 AND 500),
    message     jsonb NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX chat_sends_channel ON chat_sends (channel, id);
ALTER TABLE chat_sends ENABLE ROW LEVEL SECURITY;
