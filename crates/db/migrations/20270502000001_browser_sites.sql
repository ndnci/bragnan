-- What a site left in the assistant's browser for one person (ADR-0152): its cookies and its local storage,
-- sealed by the vault, given back when the assistant opens that site for them again.
CREATE TABLE browser_sites (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The registrable domain ("example.co.uk"), or the host itself when it has none.
    site        text NOT NULL,
    key_version integer NOT NULL,
    wrapped_dek bytea NOT NULL,
    ciphertext  bytea NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    used_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, site)
);
CREATE INDEX browser_sites_used_idx ON browser_sites (used_at);

ALTER TABLE browser_sites ENABLE ROW LEVEL SECURITY;
CREATE POLICY browser_sites_own ON browser_sites FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON browser_sites TO bragnan_app;

ALTER TABLE browser_settings ADD COLUMN keep_sites boolean NOT NULL DEFAULT true;
-- When what the sites left was last kept, so that it is not asked at every step.
ALTER TABLE browser_sessions ADD COLUMN kept_at timestamptz;
