-- Imports from other agents (ADR-0055): one row per uploaded archive, with its preview (names,
-- paths, counts and masked values only) and, once run, its report. The archive itself lives
-- only in the staging directory until the import ends.

CREATE TABLE agent_imports (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    platform    text NOT NULL CHECK (platform IN ('openclaw', 'hermes', 'claude_code', 'chatgpt')),
    file_name   text CHECK (file_name IS NULL OR char_length(file_name) <= 255),
    status      text NOT NULL DEFAULT 'previewed'
                CHECK (status IN ('previewed', 'running', 'done', 'failed', 'cancelled')),
    preview     jsonb NOT NULL,
    report      jsonb,
    created_at  timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);

CREATE INDEX agent_imports_owner ON agent_imports (tenant_id, user_id, created_at DESC);

ALTER TABLE agent_imports ENABLE ROW LEVEL SECURITY;
CREATE POLICY agent_imports_own ON agent_imports FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON agent_imports TO bragnan_app;

-- Imported conversations: read only, never continued, and imported once per source.
ALTER TABLE conversations
    ADD COLUMN imported_from text CHECK (imported_from IN ('openclaw', 'hermes', 'claude_code', 'chatgpt')),
    ADD COLUMN import_key text CHECK (import_key IS NULL OR char_length(import_key) <= 300),
    ADD CONSTRAINT conversations_import_pair CHECK ((imported_from IS NULL) = (import_key IS NULL));
CREATE UNIQUE INDEX conversations_import_key ON conversations (tenant_id, user_id, import_key)
    WHERE import_key IS NOT NULL;
