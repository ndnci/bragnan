-- The screens of tool servers (MCP Apps, ADR-0165): the pages a server shows its results in, and the calls they
-- show. Removing the server removes both; deleting a request removes its screens.

CREATE TABLE mcp_pages (
    server_id  uuid NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
    uri        text NOT NULL CHECK (uri LIKE 'ui://%' AND length(uri) <= 500),
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    html       text NOT NULL CHECK (octet_length(html) <= 2097152),
    -- The sites it may use: {connect, resources, frames}.
    sites      jsonb NOT NULL DEFAULT '{}',
    border     boolean,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (server_id, uri)
);

CREATE TABLE mcp_screens (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    run_id     uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    server_id  uuid NOT NULL,
    uri        text NOT NULL,
    -- The tool that was called, what it was given and what it gave.
    tool       text NOT NULL CHECK (length(tool) <= 128),
    arguments  jsonb NOT NULL,
    result     jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (server_id, uri) REFERENCES mcp_pages(server_id, uri) ON DELETE CASCADE
);
CREATE INDEX mcp_screens_run_idx ON mcp_screens (run_id);
CREATE INDEX mcp_screens_page_idx ON mcp_screens (server_id, uri);

ALTER TABLE mcp_pages ENABLE ROW LEVEL SECURITY;
CREATE POLICY mcp_pages_own ON mcp_pages FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON mcp_pages TO bragnan_app;

ALTER TABLE mcp_screens ENABLE ROW LEVEL SECURITY;
CREATE POLICY mcp_screens_own ON mcp_screens FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON mcp_screens TO bragnan_app;
