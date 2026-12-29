-- What another service holds, copied once into a table (ADR-0243): in the background, some rows at a time, from where it was.
CREATE TABLE data_copies (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    connection_id   uuid REFERENCES api_connections(id) ON DELETE SET NULL,
    -- The name of the service, as the person knows it: it stays when the connection is gone.
    service         text NOT NULL CHECK (char_length(service) BETWEEN 1 AND 120),
    table_id        uuid REFERENCES data_tables(id) ON DELETE SET NULL,
    conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL,
    -- The import it finishes, and the card that was ticked.
    import_id       uuid REFERENCES agent_imports(id) ON DELETE SET NULL,
    card            text CHECK (char_length(card) <= 40),
    recipe          jsonb NOT NULL CHECK (octet_length(recipe::text) <= 100000),
    status          text NOT NULL DEFAULT 'running' CHECK (status IN ('running', 'stuck', 'done', 'stopped')),
    -- Where it is: the page to read, and how many were read to the end.
    place           jsonb,
    pages           integer NOT NULL DEFAULT 0,
    -- Counted by the service, when it says so.
    total           integer,
    copied          integer NOT NULL DEFAULT 0,
    skipped         integer NOT NULL DEFAULT 0,
    emptied         integer NOT NULL DEFAULT 0,
    notes           jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(notes) = 'array'),
    -- Only the job that has this number goes on: another one that was still there stops.
    turn            integer NOT NULL DEFAULT 1,
    -- Read again from the start of the list, since something was last written: a limited number of times.
    restarts        integer NOT NULL DEFAULT 0,
    -- It waits until then, because the service asked for it or did not answer.
    resume_at       timestamptz,
    error_code      text,
    -- What the service answered, without the key.
    error_said      text CHECK (char_length(error_said) <= 400),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX data_copies_user_idx ON data_copies (user_id, created_at DESC);
CREATE INDEX data_copies_table_idx ON data_copies (table_id);
CREATE INDEX data_copies_import_idx ON data_copies (import_id) WHERE import_id IS NOT NULL;

-- Each thing that was copied, by its name in the other service: read a second time, it is not written a second time.
CREATE TABLE data_copy_rows (
    copy_id     uuid NOT NULL REFERENCES data_copies(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    outside_id  text NOT NULL CHECK (char_length(outside_id) BETWEEN 1 AND 300),
    -- Absent: the table refused it. No foreign key: a row that somebody deletes meanwhile does not come back.
    row_id      uuid,
    PRIMARY KEY (copy_id, outside_id)
);

ALTER TABLE data_copies ENABLE ROW LEVEL SECURITY;
CREATE POLICY data_copies_own ON data_copies FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE data_copy_rows ENABLE ROW LEVEL SECURITY;
CREATE POLICY data_copy_rows_own ON data_copy_rows FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON data_copies, data_copy_rows TO bragnan_app;

CREATE TRIGGER data_copies_tell AFTER INSERT OR UPDATE OR DELETE ON data_copies FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('copies');
