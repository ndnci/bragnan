-- What came from a chat with files and waits for the worker to fetch them (ADR-0184): several messages sent
-- together become one request. Rows go away once the request has started.
CREATE TABLE chat_received (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    link_id     uuid NOT NULL REFERENCES chat_links(id) ON DELETE CASCADE,
    words       text NOT NULL,
    -- Where each file is in the chat app, its name, its type; never its content.
    files       jsonb NOT NULL,
    -- The first message of the job that took it.
    taken_by    uuid,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX chat_received_link_idx ON chat_received (link_id);

ALTER TABLE chat_received ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_received_own ON chat_received FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_received TO bragnan_app;
