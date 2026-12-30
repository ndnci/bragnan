-- Folders among a person's favorites, as files are (ADR-0276).
CREATE TABLE folder_favorites (
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    folder_id   uuid NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, folder_id)
);
CREATE INDEX folder_favorites_folder_idx ON folder_favorites (folder_id);

ALTER TABLE folder_favorites ENABLE ROW LEVEL SECURITY;
CREATE POLICY folder_favorites_own ON folder_favorites FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM folders d WHERE d.id = folder_id));
GRANT SELECT, INSERT, UPDATE, DELETE ON folder_favorites TO bragnan_app;
