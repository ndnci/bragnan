-- Automations that start from what happens in a connected service (MCP Events, ADR-0166): which event each one
-- follows, and how far it has read. The definition stays in `automations` (`event_kind = 'mcp.event'`); this row
-- goes with what it follows: another event, a pause or a service that is removed starts over from now.

CREATE TABLE mcp_watches (
    -- A new one each time it starts over: what failed before no longer counts.
    id            uuid PRIMARY KEY,
    automation_id uuid NOT NULL UNIQUE REFERENCES automations(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    server_id     uuid NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
    event         text NOT NULL CHECK (length(event) BETWEEN 1 AND 200),
    arguments     jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(arguments) = 'object'),
    -- What the arguments must be, as the service said when it was first asked.
    schema        jsonb,
    -- Where to go on from, in the service's own words.
    cursor        text CHECK (length(cursor) <= 16384),
    next_at       timestamptz NOT NULL DEFAULT now(),
    -- The last time the service answered.
    seen_at       timestamptz,
    -- Why it did not, the last time: a code, and what the service said if it said something.
    error         text CHECK (length(error) <= 40),
    said          text CHECK (length(said) <= 300),
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX mcp_watches_due_idx ON mcp_watches (next_at);
CREATE INDEX mcp_watches_server_idx ON mcp_watches (server_id);

ALTER TABLE mcp_watches ENABLE ROW LEVEL SECURITY;
CREATE POLICY mcp_watches_own ON mcp_watches FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON mcp_watches TO bragnan_app;
