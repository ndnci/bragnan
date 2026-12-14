-- Imports over SSH (ADR-0057): the instance fetches the other agent's folder from the person's old
-- server with a key pair made for this import alone. The private key is sealed (purpose
-- import.ssh_key, rewrapped with the other secrets) and deleted once the folder is fetched, when
-- the person cancels, or when the import expires. No password is ever stored.
CREATE TABLE agent_import_remotes (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    host         text NOT NULL CHECK (char_length(host) BETWEEN 1 AND 253),
    port         integer NOT NULL CHECK (port BETWEEN 1 AND 65535),
    username     text NOT NULL CHECK (char_length(username) BETWEEN 1 AND 64),
    -- What is read: a known folder of the home directory, or a path the person gave.
    folder       text NOT NULL CHECK (folder IN ('openclaw', 'hermes', 'claude_code', 'path')),
    path         text NOT NULL CHECK (char_length(path) BETWEEN 1 AND 512),
    public_key   text NOT NULL,
    key_version  integer,
    wrapped_dek  bytea,
    ciphertext   bytea,
    -- The host key the person confirmed, as an OpenSSH SHA-256 fingerprint.
    host_key     text CHECK (host_key IS NULL OR char_length(host_key) <= 100),
    status       text NOT NULL DEFAULT 'waiting'
                 CHECK (status IN ('waiting', 'fetched', 'failed', 'cancelled', 'expired')),
    error        text CHECK (error IS NULL OR char_length(error) <= 100),
    import_id    uuid REFERENCES agent_imports(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL,
    finished_at  timestamptz,
    -- The key exists only while the import waits for its folder.
    CHECK (status = 'waiting' OR ciphertext IS NULL)
);

CREATE INDEX agent_import_remotes_user ON agent_import_remotes (tenant_id, user_id, created_at DESC);

ALTER TABLE agent_import_remotes ENABLE ROW LEVEL SECURITY;
CREATE POLICY agent_import_remotes_own ON agent_import_remotes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON agent_import_remotes TO bragnan_app;
