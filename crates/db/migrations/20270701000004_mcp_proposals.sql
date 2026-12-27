-- MCP servers the assistant proposes to connect (ADR-0185): {reason, outside}. `outside`: the request had
-- read content from outside before it proposed the server. Null once the person approved it, and for the
-- servers people add themselves. A proposed server is off and has no tools: nothing is sent to it before
-- the person decides.
ALTER TABLE mcp_servers
    ADD COLUMN proposal jsonb,
    ADD CONSTRAINT mcp_servers_proposal_off CHECK (proposal IS NULL OR NOT enabled);

-- The server answers without an account and announces a sign-in all the same: some of its tools need it.
-- Found when it is checked, or when one of its tools is refused.
ALTER TABLE mcp_servers ADD COLUMN sign_in_offered boolean NOT NULL DEFAULT false;
