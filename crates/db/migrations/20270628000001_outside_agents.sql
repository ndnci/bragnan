-- Agents outside Bragnan, over A2A (ADR-0214): kept like the MCP servers of a person, with the same sealed token,
-- the same review of what they offer and the same rules. They have an address, no program and no OAuth sign-in.
ALTER TABLE mcp_servers
    DROP CONSTRAINT mcp_servers_transport_check,
    DROP CONSTRAINT mcp_servers_transport_fields;

ALTER TABLE mcp_servers
    ADD CONSTRAINT mcp_servers_transport_check CHECK (transport IN ('http', 'stdio', 'a2a')),
    ADD CONSTRAINT mcp_servers_transport_fields CHECK (
        (transport = 'http' AND url IS NOT NULL AND command IS NULL)
        OR (transport = 'stdio' AND url IS NULL AND command IS NOT NULL AND oauth_connection_id IS NULL)
        OR (transport = 'a2a' AND url IS NOT NULL AND command IS NULL AND oauth_connection_id IS NULL)
    );
