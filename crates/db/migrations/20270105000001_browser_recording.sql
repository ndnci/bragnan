-- Browser recordings (BR-003, ADR-0030): whether the assistant keeps a picture of the page after
-- each of its browser steps, and how long. Pictures are Files (provenance browser_recording),
-- deleted for good past the retention; nothing is recorded unless the person turns it on.
CREATE TABLE browser_settings (
    user_id        uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    recording      text NOT NULL DEFAULT 'off' CHECK (recording IN ('off', 'captures')),
    retention_days integer NOT NULL DEFAULT 30 CHECK (retention_days BETWEEN 1 AND 365),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE browser_settings ENABLE ROW LEVEL SECURITY;
CREATE POLICY browser_settings_own ON browser_settings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON browser_settings TO bragnan_app;

-- Finding a person's recordings, and those past their retention.
CREATE INDEX files_browser_recordings_idx ON files (created_by, created_at)
    WHERE provenance->>'source' = 'browser_recording';
