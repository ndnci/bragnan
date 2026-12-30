-- Pages people arrange (ADR-0260): each belongs to one person. Its tiles are on a grid of 12 columns, counted from zero.
CREATE TABLE pages (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    -- The name of an icon of the interface.
    icon        text CHECK (icon IS NULL OR icon ~ '^[a-z][a-z0-9-]{0,39}$'),
    -- One of the colours of the interface (ADR-0258); without it, the one of the person.
    colour      text CHECK (colour IS NULL OR colour ~ '^[a-z]{1,20}$'),
    position    double precision NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id, id)
);
CREATE INDEX pages_user_idx ON pages (user_id, position, id);

CREATE TABLE page_tiles (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    page_id     uuid NOT NULL,
    tenant_id   uuid NOT NULL,
    user_id     uuid NOT NULL,
    -- One of contracts/page-tiles.json, checked by the server.
    kind        text NOT NULL CHECK (kind ~ '^[a-z]{1,20}$'),
    title       text CHECK (title IS NULL OR char_length(title) BETWEEN 1 AND 120),
    colour      text CHECK (colour IS NULL OR colour ~ '^[a-z]{1,20}$'),
    config      jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(config) = 'object'),
    x           integer NOT NULL CHECK (x BETWEEN 0 AND 11),
    y           integer NOT NULL CHECK (y BETWEEN 0 AND 999),
    w           integer NOT NULL CHECK (w BETWEEN 1 AND 12),
    h           integer NOT NULL CHECK (h BETWEEN 1 AND 30),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (x + w <= 12),
    FOREIGN KEY (tenant_id, user_id, page_id) REFERENCES pages(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE INDEX page_tiles_page_idx ON page_tiles (page_id, y, x);

ALTER TABLE pages ENABLE ROW LEVEL SECURITY;
ALTER TABLE page_tiles ENABLE ROW LEVEL SECURITY;
CREATE POLICY pages_own ON pages FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY page_tiles_own ON page_tiles FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON pages, page_tiles TO bragnan_app;

-- Told as they change (ADR-0189), on every device of the person.
CREATE TRIGGER pages_tell AFTER INSERT OR UPDATE OR DELETE ON pages FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('pages');
CREATE TRIGGER page_tiles_tell AFTER INSERT OR UPDATE OR DELETE ON page_tiles FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('pages');
