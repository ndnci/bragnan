-- An API that acts for somebody once they signed in on a page of its own (ADR-0272): the sign-in it uses. Its
-- tokens are sealed in oauth_connections, never here. NULL: another way of signing in, or not signed in yet.
ALTER TABLE api_connections
    ADD COLUMN oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE SET NULL;
CREATE INDEX api_connections_oauth_idx ON api_connections (oauth_connection_id) WHERE oauth_connection_id IS NOT NULL;
