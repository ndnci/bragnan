-- Subscriptions a person already pays for (ADR-0070): a ChatGPT plan through OpenAI's sign-in for
-- open-source apps, and an OpenRouter key made by OpenRouter's own sign-in (OAuth PKCE).

-- Sign-ins for models, next to those for email and MCP servers.
ALTER TABLE oauth_connections DROP CONSTRAINT oauth_connections_provider_check;
ALTER TABLE oauth_connections ADD CONSTRAINT oauth_connections_provider_check
    CHECK (provider IN ('google', 'microsoft', 'mcp', 'chatgpt', 'openrouter'));
ALTER TABLE oauth_connections DROP CONSTRAINT oauth_connections_purpose_check;
ALTER TABLE oauth_connections ADD CONSTRAINT oauth_connections_purpose_check
    CHECK (purpose IN ('mail', 'mcp', 'model'));
-- Who the person is at the service, from a verified ID token (ChatGPT): a later sign-in must be
-- the same account before it replaces the tokens.
ALTER TABLE oauth_connections ADD COLUMN subject text CHECK (length(subject) <= 255);

ALTER TABLE oauth_attempts DROP CONSTRAINT oauth_attempts_provider_check;
ALTER TABLE oauth_attempts ADD CONSTRAINT oauth_attempts_provider_check
    CHECK (provider IN ('google', 'microsoft', 'mcp', 'chatgpt', 'openrouter'));
ALTER TABLE oauth_attempts DROP CONSTRAINT oauth_attempts_purpose_check;
ALTER TABLE oauth_attempts ADD CONSTRAINT oauth_attempts_purpose_check
    CHECK (purpose IN ('mail', 'mcp', 'model'));

-- A ChatGPT plan answers through the person's own sign-in: the provider uses that connection
-- instead of a key, belongs to that person only, and goes when the connection goes.
ALTER TABLE model_providers
    ADD COLUMN oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE CASCADE,
    ADD CONSTRAINT model_providers_chatgpt_check CHECK (
        kind <> 'chatgpt' OR (owner_user_id IS NOT NULL AND oauth_connection_id IS NOT NULL));

-- The ChatGPT clients a person registered (one per ChatGPT account and workspace). OpenAI asks
-- apps to keep the issued client ID and reuse it for later sign-ins to the same account, also
-- after signing out. Nothing secret: the tokens are in oauth_connections.
CREATE TABLE chatgpt_registrations (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    client_id     text NOT NULL CHECK (length(client_id) BETWEEN 1 AND 500),
    -- The verified ID token's subject and, when it has one, its email (a hint for the next sign-in).
    subject       text NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
    email         text CHECK (length(email) <= 254),
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_used_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, client_id)
);
ALTER TABLE chatgpt_registrations ENABLE ROW LEVEL SECURITY;
CREATE POLICY chatgpt_registrations_own ON chatgpt_registrations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chatgpt_registrations TO bragnan_app;

-- This instance as an "agent host" for OpenAI: a stable, opaque identifier chosen once, before the
-- first sign-in (a UUIDv4 URN). It names no person and is not a credential.
ALTER TABLE instance_settings
    ADD COLUMN agent_host_id text NOT NULL DEFAULT ('urn:uuid:' || gen_random_uuid()::text)
        CHECK (agent_host_id LIKE 'urn:uuid:%');
