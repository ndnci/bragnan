-- Files people make tables of (ADR-0182): CSV, Excel, the archive of Notion. The file waits here until the person says what
-- each column is, then the worker writes its rows, some hundreds at a time. It is gone as soon as the last one is written,
-- or after a day when nothing was decided.

CREATE TABLE data_imports (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    file_name     text NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 255),
    content       bytea CHECK (octet_length(content) <= 20971520),
    status        text NOT NULL DEFAULT 'read' CHECK (status IN ('read', 'running', 'done', 'failed', 'cancelled')),
    -- What the person decided: the sheet, and where each column goes.
    plan          jsonb CHECK (plan IS NULL OR octet_length(plan::text) <= 200000),
    table_id      uuid REFERENCES data_tables(id) ON DELETE SET NULL,
    -- The table was made for it.
    made_table    boolean NOT NULL DEFAULT false,
    total         integer NOT NULL DEFAULT 0,
    done          integer NOT NULL DEFAULT 0,
    created       integer NOT NULL DEFAULT 0,
    updated       integer NOT NULL DEFAULT 0,
    -- Rows that could not be kept, cells left empty, and the first of them: [{row, column, value, code}].
    skipped       integer NOT NULL DEFAULT 0,
    emptied       integer NOT NULL DEFAULT 0,
    notes         jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(notes) = 'array'),
    error_code    text,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX data_imports_user_idx ON data_imports (user_id, created_at DESC);
CREATE INDEX data_imports_table_idx ON data_imports (table_id);

ALTER TABLE data_imports ENABLE ROW LEVEL SECURITY;
CREATE POLICY data_imports_own ON data_imports FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON data_imports TO bragnan_app;
