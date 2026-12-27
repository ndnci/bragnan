-- Tables people make for what they follow (ADR-0182): job applications, prospects, stock, readings…
--
-- A table belongs to a workspace, with the rule of the tasks: every member reads it; owners, admins and members change it;
-- viewers only read. Its columns are rows of data_fields, never columns of the database: `cells` holds the values of a row
-- by the key of their column, checked by the server before they are written.

CREATE TABLE data_tables (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL,
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    description   text CHECK (description IS NULL OR char_length(description) <= 4000),
    -- The name of an icon of the interface.
    icon          text CHECK (icon IS NULL OR icon ~ '^[a-z][a-z0-9-]{0,39}$'),
    color         text NOT NULL DEFAULT 'violet' CHECK (color IN ('violet', 'blue', 'green', 'amber', 'red', 'grey')),
    position      double precision NOT NULL DEFAULT 0,
    archived_at   timestamptz,
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_by_agent boolean NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, workspace_id, id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX data_tables_ws_idx ON data_tables (workspace_id, position);

CREATE TABLE data_fields (
    id            uuid PRIMARY KEY,
    table_id      uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    -- What formulas, automations and the terminal call it: made from its first name, and it never changes.
    key           text NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{0,59}$'),
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    kind          text NOT NULL CHECK (kind IN ('text', 'long_text', 'number', 'money', 'checkbox', 'date', 'date_time',
                      'choice', 'tags', 'url', 'email', 'phone', 'person', 'file', 'row', 'task', 'formula')),
    options       jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(options) = 'object'),
    required      boolean NOT NULL DEFAULT false,
    -- Two rows cannot have the same value.
    is_unique     boolean NOT NULL DEFAULT false,
    position      double precision NOT NULL DEFAULT 0,
    created_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id, table_id) REFERENCES data_tables(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX data_fields_key_idx ON data_fields (table_id, key);
CREATE UNIQUE INDEX data_fields_name_idx ON data_fields (table_id, lower(name));

CREATE TABLE data_rows (
    id            uuid PRIMARY KEY,
    table_id      uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    cells         jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(cells) = 'object'),
    -- What a search reads: the texts and the names of the choices, in lower case.
    words         text NOT NULL DEFAULT '',
    -- `key=value` of the columns where two rows cannot have the same value, compared without case nor outer spaces.
    uniques       text[] NOT NULL DEFAULT '{}',
    position      double precision NOT NULL DEFAULT 0,
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_by_agent boolean NOT NULL DEFAULT false,
    created_run_id uuid REFERENCES runs(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, workspace_id, id),
    FOREIGN KEY (tenant_id, workspace_id, table_id) REFERENCES data_tables(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX data_rows_table_idx ON data_rows (table_id, position, id);
CREATE INDEX data_rows_uniques_idx ON data_rows USING gin (uniques);
-- Which rows name this one.
CREATE INDEX data_rows_cells_idx ON data_rows USING gin (cells jsonb_path_ops);

-- A way of looking at a table that was given a name: its filters, its order, what it shows.
CREATE TABLE data_views (
    id            uuid PRIMARY KEY,
    table_id      uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    kind          text NOT NULL CHECK (kind IN ('grid', 'columns', 'calendar', 'chart')),
    config        jsonb NOT NULL DEFAULT '{}'::jsonb
                  CHECK (jsonb_typeof(config) = 'object' AND octet_length(config::text) <= 20000),
    position      double precision NOT NULL DEFAULT 0,
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id, table_id) REFERENCES data_tables(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX data_views_table_idx ON data_views (table_id, position);

-- Who changed what in a row: a person, or their agent and the request that acted.
CREATE TABLE data_row_events (
    id            uuid PRIMARY KEY,
    row_id        uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    actor_user_id uuid REFERENCES users(id) ON DELETE SET NULL,
    by_agent      boolean NOT NULL DEFAULT false,
    run_id        uuid REFERENCES runs(id) ON DELETE SET NULL,
    kind          text NOT NULL CHECK (kind IN ('created', 'changed')),
    -- {"<key of the column>": [before, after]}
    data          jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id, row_id) REFERENCES data_rows(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX data_row_events_row_idx ON data_row_events (row_id, created_at);

ALTER TABLE data_tables ENABLE ROW LEVEL SECURITY;
ALTER TABLE data_fields ENABLE ROW LEVEL SECURITY;
ALTER TABLE data_rows ENABLE ROW LEVEL SECURITY;
ALTER TABLE data_views ENABLE ROW LEVEL SECURITY;
ALTER TABLE data_row_events ENABLE ROW LEVEL SECURITY;

CREATE POLICY data_tables_read ON data_tables FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY data_tables_write ON data_tables FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY data_fields_read ON data_fields FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY data_fields_write ON data_fields FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY data_rows_read ON data_rows FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY data_rows_write ON data_rows FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY data_views_read ON data_views FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY data_views_write ON data_views FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY data_row_events_read ON data_row_events FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY data_row_events_append ON data_row_events FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id)
                AND (actor_user_id IS NULL OR actor_user_id = app_user()));

GRANT SELECT, INSERT, UPDATE, DELETE ON data_tables, data_fields, data_rows, data_views TO bragnan_app;
GRANT SELECT, INSERT ON data_row_events TO bragnan_app;
