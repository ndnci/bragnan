-- Tables and views a person keeps on their home screen, with how many rows they have (ADR-0182). Personal, even for a
-- table of a shared space.

CREATE TABLE data_pins (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    table_id      uuid NOT NULL REFERENCES data_tables(id) ON DELETE CASCADE,
    -- One of its views; without it, every row.
    view_id       uuid REFERENCES data_views(id) ON DELETE CASCADE,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE NULLS NOT DISTINCT (user_id, table_id, view_id)
);
CREATE INDEX data_pins_table_idx ON data_pins (table_id);
CREATE INDEX data_pins_view_idx ON data_pins (view_id);

ALTER TABLE data_pins ENABLE ROW LEVEL SECURITY;
CREATE POLICY data_pins_own ON data_pins FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON data_pins TO bragnan_app;
