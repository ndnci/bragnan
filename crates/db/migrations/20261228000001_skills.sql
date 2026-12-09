-- Skills (§14, ADR-0019): procedures the agent follows, written by the person, proposed by the
-- agent or imported. Text only: a skill never runs code and never grants a permission. Anything
-- not written by the person waits for their review before the agent may use it.

CREATE TABLE skills (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name          text NOT NULL CHECK (name ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND char_length(name) <= 64),
    description   text NOT NULL CHECK (char_length(description) BETWEEN 1 AND 500),
    instructions  text NOT NULL CHECK (char_length(instructions) BETWEEN 1 AND 20000),
    -- Tools the procedure uses (names). Informational for review: policies still decide.
    tools         text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tools) <= 20),
    -- Who wrote it: 'user', 'agent' (proposed in a conversation) or 'import' (a SKILL.md file).
    source        text NOT NULL CHECK (source IN ('user', 'agent', 'import')),
    -- Where it came from: file name, sha256, author, url, license, version (imports); run id (agent).
    origin        jsonb NOT NULL DEFAULT '{}',
    status        text NOT NULL CHECK (status IN ('active', 'review', 'disabled')),
    version       integer NOT NULL DEFAULT 1,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    reviewed_at   timestamptz,
    UNIQUE (tenant_id, user_id, name)
);

ALTER TABLE skills ENABLE ROW LEVEL SECURITY;
CREATE POLICY skills_own ON skills FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON skills TO bragnan_app;
