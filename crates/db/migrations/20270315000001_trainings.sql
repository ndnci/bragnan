-- Training (ADR-0114): models a person trains on their own tables. The work is done step by step in a
-- workshop named by the row; the model is an ONNX file in their Files.

CREATE TABLE trainings (
    -- Names the workshop it is trained in.
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    status          text NOT NULL DEFAULT 'queued'
                    CHECK (status IN ('queued', 'training', 'ready', 'failed', 'stopped')),
    -- {goal, target, separator, order?, ignore}: what is foreseen, from what.
    job             jsonb NOT NULL,
    -- The table; its name stays once the file is gone.
    file_id         uuid REFERENCES files(id) ON DELETE SET NULL,
    file_name       text NOT NULL CHECK (char_length(file_name) <= 255),
    part            integer NOT NULL DEFAULT 0 CHECK (part >= 0),
    parts           integer NOT NULL DEFAULT 0 CHECK (parts >= part),
    -- What was measured, once ready.
    report          jsonb,
    model_file_id   uuid REFERENCES files(id) ON DELETE SET NULL,
    -- Why it failed: a code, whose text is in the app.
    error           text CHECK (length(error) <= 60),
    -- The request that asked for it.
    run_id          uuid REFERENCES runs(id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    finished_at     timestamptz
);
CREATE INDEX trainings_person_idx ON trainings (user_id, created_at DESC);
-- One at a time for each person: it takes the server's processors for minutes.
CREATE UNIQUE INDEX trainings_one_at_a_time ON trainings (user_id) WHERE status IN ('queued', 'training');

ALTER TABLE trainings ENABLE ROW LEVEL SECURITY;
CREATE POLICY trainings_own ON trainings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON trainings TO bragnan_app;

-- What a model was asked: a whole table, or a few rows typed by hand.
CREATE TABLE training_predictions (
    -- Names the workshop it is done in.
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    training_id     uuid NOT NULL REFERENCES trainings(id) ON DELETE CASCADE,
    file_id         uuid REFERENCES files(id) ON DELETE SET NULL,
    file_name       text CHECK (char_length(file_name) <= 255),
    separator       text NOT NULL DEFAULT ',' CHECK (length(separator) = 1),
    rows            jsonb,
    status          text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'ready', 'failed')),
    -- {rows, column, missing, first}
    result          jsonb,
    result_file_id  uuid REFERENCES files(id) ON DELETE SET NULL,
    error           text CHECK (length(error) <= 60),
    created_at      timestamptz NOT NULL DEFAULT now(),
    CHECK (file_name IS NOT NULL OR rows IS NOT NULL)
);
CREATE INDEX training_predictions_training_idx ON training_predictions (training_id, created_at DESC);

ALTER TABLE training_predictions ENABLE ROW LEVEL SECURITY;
CREATE POLICY training_predictions_own ON training_predictions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON training_predictions TO bragnan_app;

-- Their workshops go with them, as those of people do.
CREATE TRIGGER trainings_removed AFTER DELETE ON trainings
    FOR EACH ROW EXECUTE FUNCTION remove_workshop_home();
CREATE TRIGGER training_predictions_removed AFTER DELETE ON training_predictions
    FOR EACH ROW EXECUTE FUNCTION remove_workshop_home();
