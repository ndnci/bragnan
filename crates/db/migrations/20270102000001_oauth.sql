-- OAuth connections (C-005, ADR-0024): accounts a person signs in to at another service so that
-- Bragnan may act there (email at Google or Microsoft, MCP servers), with their tokens sealed,
-- the scopes granted and their state.

CREATE TABLE oauth_connections (
    id                  uuid PRIMARY KEY,
    tenant_id           uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id             uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- google and microsoft: apps the administrator registered; mcp: found and registered on the fly.
    provider            text NOT NULL CHECK (provider IN ('google', 'microsoft', 'mcp')),
    -- What the connection is for.
    purpose             text NOT NULL CHECK (purpose IN ('mail', 'mcp')),
    -- Who the person is at the service (an email address, or the server's name).
    account             text NOT NULL CHECK (length(account) BETWEEN 1 AND 254),
    -- MCP: the authorization server, its endpoints, the client Bragnan registered and the protected
    -- resource. NULL for configured providers (their endpoints come from the configuration).
    issuer              text CHECK (length(issuer) <= 2000),
    token_endpoint      text CHECK (length(token_endpoint) <= 2000),
    revocation_endpoint text CHECK (length(revocation_endpoint) <= 2000),
    client_id           text CHECK (length(client_id) <= 500),
    -- How Bragnan authenticates at the token endpoint (none: a public client with PKCE only).
    client_auth         text CHECK (client_auth IN ('none', 'basic', 'post')),
    resource            text CHECK (length(resource) <= 2000),
    scopes_requested    text[] NOT NULL DEFAULT '{}' CHECK (cardinality(scopes_requested) <= 50),
    scopes_granted      text[] NOT NULL DEFAULT '{}' CHECK (cardinality(scopes_granted) <= 50),
    -- {access_token, refresh_token, client_secret}, envelope-encrypted (purpose oauth.tokens).
    key_version         integer NOT NULL,
    wrapped_dek         bytea NOT NULL,
    ciphertext          bytea NOT NULL,
    access_expires_at   timestamptz,
    -- Whether the service gave a refresh token (without one, the connection ends with its access token).
    has_refresh_token   boolean NOT NULL DEFAULT false,
    -- active, or why it cannot be used: needs_reconnect (refused by the service), missing_scopes,
    -- unreachable (the last refresh could not reach the service; retried on next use).
    status              text NOT NULL DEFAULT 'active' CHECK (length(status) <= 40),
    refreshed_at        timestamptz,
    last_used_at        timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX oauth_connections_user_idx ON oauth_connections (user_id);

ALTER TABLE oauth_connections ENABLE ROW LEVEL SECURITY;
CREATE POLICY oauth_connections_own ON oauth_connections FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON oauth_connections TO bragnan_app;

-- A sign-in in progress: single use, 10 minutes, completed only by the person who started it.
CREATE TABLE oauth_attempts (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    state_hash  bytea NOT NULL UNIQUE CHECK (length(state_hash) = 32),
    provider    text NOT NULL CHECK (provider IN ('google', 'microsoft', 'mcp')),
    purpose     text NOT NULL CHECK (purpose IN ('mail', 'mcp')),
    -- The mail account or MCP server signed in again, or that the sign-in completes.
    target_id   uuid,
    -- What the callback needs that is not secret: endpoints, client ID, resource, scopes, names.
    context     jsonb NOT NULL DEFAULT '{}',
    -- {code_verifier, client_secret}, envelope-encrypted (purpose oauth.attempt).
    key_version integer NOT NULL,
    wrapped_dek bytea NOT NULL,
    ciphertext  bytea NOT NULL,
    expires_at  timestamptz NOT NULL,
    consumed_at timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX oauth_attempts_expiry_idx ON oauth_attempts (expires_at);

ALTER TABLE oauth_attempts ENABLE ROW LEVEL SECURITY;
CREATE POLICY oauth_attempts_own ON oauth_attempts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON oauth_attempts TO bragnan_app;

-- Email accounts can sign in with OAuth (XOAUTH2) instead of a password.
ALTER TABLE mail_accounts
    ADD COLUMN oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE SET NULL,
    ADD COLUMN auth text NOT NULL DEFAULT 'password' CHECK (auth IN ('password', 'oauth')),
    ALTER COLUMN key_version DROP NOT NULL,
    ALTER COLUMN wrapped_dek DROP NOT NULL,
    ALTER COLUMN ciphertext DROP NOT NULL,
    ADD CONSTRAINT mail_accounts_secret_check CHECK (
        (ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL)
        AND (auth = 'oauth' OR ciphertext IS NOT NULL));

-- MCP servers can sign in with OAuth instead of a fixed token.
ALTER TABLE mcp_servers
    ADD COLUMN oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE SET NULL;
