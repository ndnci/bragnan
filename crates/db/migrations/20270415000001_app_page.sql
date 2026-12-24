-- The page of an app made from an answer (ADR-0139).

-- Which of their connections a person chose for each API the page of an app names.
CREATE TABLE app_connections (
    tenant_id      uuid NOT NULL,
    user_id        uuid NOT NULL,
    app_id         text NOT NULL,
    name           text NOT NULL CHECK (name ~ '^[a-z0-9_-]{1,16}$'),
    connection_id  uuid NOT NULL REFERENCES api_connections(id) ON DELETE CASCADE,
    PRIMARY KEY (tenant_id, user_id, app_id, name),
    FOREIGN KEY (tenant_id, user_id, app_id) REFERENCES app_installs ON DELETE CASCADE
);
CREATE INDEX app_connections_connection ON app_connections (connection_id);

ALTER TABLE app_connections ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_connections_own ON app_connections FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_connections TO bragnan_app;

-- What the views of such a page read is kept like that of an answer: with the installed app instead of
-- a request.
ALTER TABLE answer_live DROP CONSTRAINT answer_live_pkey;
ALTER TABLE answer_live ALTER COLUMN run_id DROP NOT NULL;
ALTER TABLE answer_live
    ADD COLUMN user_id uuid,
    ADD COLUMN app_id  text,
    ADD CONSTRAINT answer_live_place CHECK ((run_id IS NULL) = (app_id IS NOT NULL) AND (app_id IS NULL) = (user_id IS NULL)),
    ADD CONSTRAINT answer_live_app FOREIGN KEY (tenant_id, user_id, app_id) REFERENCES app_installs ON DELETE CASCADE;
CREATE UNIQUE INDEX answer_live_of_run ON answer_live (run_id, part) WHERE run_id IS NOT NULL;
CREATE UNIQUE INDEX answer_live_of_app ON answer_live (tenant_id, user_id, app_id, part) WHERE app_id IS NOT NULL;

DROP POLICY answer_live_owner ON answer_live;
CREATE POLICY answer_live_owner ON answer_live FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant()
           AND (user_id = app_user() OR EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user())))
    WITH CHECK (tenant_id = app_tenant()
           AND (user_id = app_user() OR EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user())));
