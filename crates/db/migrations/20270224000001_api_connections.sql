-- Web APIs people connect their assistant to (ADR-0089). The key is always an item of the vault:
-- these tables hold where the API is and what it can do, never a secret.

CREATE TABLE api_connections (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    -- How the assistant names it.
    slug            text NOT NULL CHECK (slug ~ '^[a-z0-9]{1,16}$'),
    -- What the person approved: a ready-made service, or an address with how to sign in to it.
    -- NULL while a connection proposed by the assistant waits for its first approval.
    setup           jsonb,
    -- The item of the vault that holds the key; NULL: none needed, or its item was deleted.
    secret_id       uuid REFERENCES secrets(id) ON DELETE SET NULL,
    -- The assistant may also create, change and delete things there. Off until the person says so.
    allow_changes   boolean NOT NULL DEFAULT false,
    enabled         boolean NOT NULL DEFAULT true,
    -- What the assistant proposes, not used until the person approves it:
    -- {setup, reason, allow_changes, operations}.
    proposal        jsonb,
    -- ok, unchecked (nothing can tell), proposed, or the code of the last failure.
    status          text NOT NULL DEFAULT 'unchecked' CHECK (length(status) <= 40),
    -- Where the operations came from: none, document, schema, listed, written.
    source          text NOT NULL DEFAULT 'none' CHECK (length(source) <= 20),
    -- Why the document could not be read, when it could not.
    source_status   text CHECK (length(source_status) <= 40),
    checked_at      timestamptz,
    last_used_at    timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, slug),
    CHECK (setup IS NOT NULL OR proposal IS NOT NULL)
);
CREATE INDEX api_connections_secret_idx ON api_connections (secret_id) WHERE secret_id IS NOT NULL;

ALTER TABLE api_connections ENABLE ROW LEVEL SECURITY;
CREATE POLICY api_connections_own ON api_connections FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON api_connections TO bragnan_app;

-- What each API can do, read from its document.
CREATE TABLE api_operations (
    connection_id   uuid NOT NULL REFERENCES api_connections(id) ON DELETE CASCADE,
    position        integer NOT NULL,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind            text NOT NULL CHECK (kind IN ('rest', 'query', 'mutation', 'type')),
    name            text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    method          text CHECK (length(method) <= 10),
    path            text CHECK (length(path) <= 2000),
    summary         text NOT NULL DEFAULT '',
    detail          text NOT NULL DEFAULT '',
    search          tsvector NOT NULL,
    PRIMARY KEY (connection_id, position)
);
CREATE INDEX api_operations_search_idx ON api_operations USING gin (search);
CREATE INDEX api_operations_name_idx ON api_operations (connection_id, name);

ALTER TABLE api_operations ENABLE ROW LEVEL SECURITY;
CREATE POLICY api_operations_own ON api_operations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON api_operations TO bragnan_app;
