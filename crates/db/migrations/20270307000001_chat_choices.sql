-- Chat apps without buttons (ADR-0102): the answers of the last question a chat got, in the order
-- they were numbered in it. The person replies with a number; the row goes once used.
CREATE TABLE chat_choices (
    link_id     uuid PRIMARY KEY REFERENCES chat_links(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- What pressing each button would have sent.
    answers     text[] NOT NULL CHECK (cardinality(answers) BETWEEN 1 AND 10),
    -- The chat message that asked, to say what was chosen once answered.
    message_ref text CHECK (length(message_ref) <= 200),
    sent_at     timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE chat_choices ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_choices_own ON chat_choices FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_choices TO bragnan_app;
