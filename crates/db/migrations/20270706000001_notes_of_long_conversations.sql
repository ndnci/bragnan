-- Long conversations (ADR-0232): what stands, in what a model is sent, for the older messages of a conversation.
-- The messages themselves stay. `covered`: which messages exactly, as a digest of their identifiers in order, so that
-- the notes serve only where those same messages would have been sent (another version, another topic: no).
CREATE TABLE conversation_notes (
    conversation_id uuid NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    covered         bytea NOT NULL CHECK (octet_length(covered) = 32),
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    context_id      uuid REFERENCES contexts(id) ON DELETE CASCADE,
    upto            uuid NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    messages        integer NOT NULL CHECK (messages > 0),
    content         text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 60000),
    created_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (conversation_id, covered)
);
CREATE INDEX conversation_notes_context_idx ON conversation_notes (context_id) WHERE context_id IS NOT NULL;
CREATE INDEX conversation_notes_upto_idx ON conversation_notes (upto);
ALTER TABLE conversation_notes ENABLE ROW LEVEL SECURITY;
CREATE POLICY conversation_notes_owner ON conversation_notes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON conversation_notes TO bragnan_app;

-- What is deleted is not kept in notes: those that may tell of a message go with it.
CREATE FUNCTION conversation_notes_forget() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    DELETE FROM conversation_notes n USING (SELECT DISTINCT conversation_id, context_id FROM gone) g
     WHERE n.conversation_id = g.conversation_id OR n.context_id = g.context_id;
    RETURN NULL;
END $$;
CREATE TRIGGER messages_notes_forget AFTER DELETE ON messages
    REFERENCING OLD TABLE AS gone FOR EACH STATEMENT EXECUTE FUNCTION conversation_notes_forget();

-- Who may change the setting. `bragnan_settings::Unit::capability` says the same.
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
                        'topics', 'private_hours', 'private_listed', 'wake_phrase', 'thinking',
                        'go_on_alone', 'compaction') THEN 'models'
        WHEN p_unit = 'home_layout' OR p_unit LIKE 'feature\_%' THEN 'features'
        ELSE 'server' END
$$;
