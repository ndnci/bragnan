-- Password managers connected to the vault (ADR-0048).
--
-- vault_sources: a password manager a person connected, read-only. Its access token lives in the
-- vault like any connector token (`token_secret_id`, envelope-encrypted, never handed out); only
-- the vaults listed in `vault_ids` are read.
-- secrets gains `source_id` and `source_ref`: an item of such a source. Bragnan keeps its name,
-- site and kind, never its values: they are read from the password manager each time they are
-- used. Such an item's sealed content is only its reference, and the item is removed with its
-- source.

CREATE TABLE vault_sources (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id     uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    owner_user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind             text NOT NULL CHECK (kind IN ('1password_connect')),
    name             text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    url              text NOT NULL CHECK (char_length(url) BETWEEN 1 AND 2000),
    vault_ids        text[] NOT NULL CHECK (cardinality(vault_ids) BETWEEN 1 AND 20),
    token_secret_id  uuid NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
    items            integer NOT NULL DEFAULT 0,
    synced_at        timestamptz,
    -- The last sync's problem, as an error code ("unreachable", "unauthorized"...), or NULL.
    error            text,
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX vault_sources_owner ON vault_sources (tenant_id, owner_user_id);

ALTER TABLE vault_sources ENABLE ROW LEVEL SECURITY;
CREATE POLICY vault_sources_owner ON vault_sources FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND owner_user_id = app_user() AND workspace_id = ANY (app_workspaces()));
GRANT SELECT, INSERT, UPDATE, DELETE ON vault_sources TO bragnan_app;

ALTER TABLE secrets
    ADD COLUMN source_id  uuid REFERENCES vault_sources(id) ON DELETE CASCADE,
    ADD COLUMN source_ref text CHECK (source_ref IS NULL OR char_length(source_ref) BETWEEN 3 AND 200),
    ADD CONSTRAINT secrets_source_ref CHECK ((source_id IS NULL) = (source_ref IS NULL));
CREATE UNIQUE INDEX secrets_source_item ON secrets (source_id, source_ref) WHERE source_id IS NOT NULL;
