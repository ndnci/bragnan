-- MCP (C-003, ADR-0023): servers a person connects their assistant to, with the tool definitions
-- they reviewed, and the runs made through Bragnan's own MCP endpoint.

CREATE TABLE mcp_servers (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name             text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    -- Prefix of the tools' names for the agent: mcp_<slug>_<tool>.
    slug             text NOT NULL CHECK (slug ~ '^[a-z0-9]{1,16}$'),
    url              text NOT NULL CHECK (length(url) BETWEEN 8 AND 2000),
    -- Optional bearer token, envelope-encrypted (purpose mcp.token; rewrapped with the others).
    key_version      integer,
    wrapped_dek      bytea,
    ciphertext       bytea,
    enabled          boolean NOT NULL DEFAULT true,
    -- What the server said about itself at the last check.
    server_name      text CHECK (length(server_name) <= 200),
    server_version   text CHECK (length(server_version) <= 100),
    protocol_version text CHECK (length(protocol_version) <= 20),
    -- The tools the person accepted: [{name, title, description, input_schema, output_schema,
    -- read_only, destructive}]. Only these are offered to the agent.
    tools            jsonb NOT NULL DEFAULT '[]',
    tools_hash       text NOT NULL DEFAULT '',
    -- Tools the person turned off (names as the server gives them).
    disabled_tools   text[] NOT NULL DEFAULT '{}' CHECK (cardinality(disabled_tools) <= 500),
    -- A refresh found different definitions: shown for review, not used until accepted.
    pending_tools    jsonb,
    -- Last connection check: ok, or an error code.
    status           text NOT NULL DEFAULT 'unknown' CHECK (length(status) <= 40),
    checked_at       timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, slug),
    CHECK ((ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL))
);
CREATE INDEX mcp_servers_user_idx ON mcp_servers (user_id) WHERE enabled;

ALTER TABLE mcp_servers ENABLE ROW LEVEL SECURITY;
CREATE POLICY mcp_servers_own ON mcp_servers FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON mcp_servers TO bragnan_app;

-- Tool calls made by other programs through Bragnan's MCP endpoint are runs of their own.
ALTER TABLE runs DROP CONSTRAINT IF EXISTS runs_trigger_check;
ALTER TABLE runs ADD CONSTRAINT runs_trigger_check
    CHECK (trigger IN ('user', 'automation', 'channel', 'system', 'mcp'));
