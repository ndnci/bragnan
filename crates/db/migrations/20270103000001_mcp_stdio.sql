-- MCP servers over stdio (C-003, ADR-0027): a program started in the code sandbox instead of an
-- address. The program's environment (credentials it needs) is sealed in the same columns as an
-- HTTP server's token (purpose mcp.token); only the variables' names are kept in clear.
ALTER TABLE mcp_servers
    ADD COLUMN transport text NOT NULL DEFAULT 'http' CHECK (transport IN ('http', 'stdio')),
    ADD COLUMN command text[] CHECK (cardinality(command) BETWEEN 1 AND 64),
    ADD COLUMN env_names text[] NOT NULL DEFAULT '{}' CHECK (cardinality(env_names) <= 64),
    -- Reach the network through the sandbox's egress proxy.
    ADD COLUMN network boolean NOT NULL DEFAULT false,
    ALTER COLUMN url DROP NOT NULL;

ALTER TABLE mcp_servers ADD CONSTRAINT mcp_servers_transport_fields CHECK (
    (transport = 'http' AND url IS NOT NULL AND command IS NULL)
    OR (transport = 'stdio' AND url IS NULL AND command IS NOT NULL AND oauth_connection_id IS NULL)
);
