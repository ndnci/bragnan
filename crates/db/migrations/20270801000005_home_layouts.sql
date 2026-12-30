-- The arrangements of the home screen people make (ADR-0259). `settings` is always written the same way
-- (`bragnan_core::layouts::made`): nobody keeps the same one twice under two names.
CREATE TABLE home_layouts (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    settings    text NOT NULL CHECK (char_length(settings) <= 1000),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT home_layouts_once UNIQUE (user_id, settings)
);
CREATE UNIQUE INDEX home_layouts_name ON home_layouts (user_id, lower(name));

ALTER TABLE home_layouts ENABLE ROW LEVEL SECURITY;
CREATE POLICY home_layouts_own ON home_layouts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON home_layouts TO bragnan_app;
