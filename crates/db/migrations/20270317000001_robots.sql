-- Robots that learn by trying, in a simulation (ADR-0114, level 3). The work is done step by step in a
-- workshop named by the row; one of its tries and what it learned are files of the person.

CREATE TABLE robots (
    -- Names the workshop it learns in.
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    task            text NOT NULL CHECK (task IN ('balance', 'swim', 'run', 'hop', 'walk')),
    -- How long it tries.
    minutes         integer NOT NULL CHECK (minutes BETWEEN 1 AND 60),
    -- It also learns in worlds that are a little different.
    varied          boolean NOT NULL DEFAULT false,
    status          text NOT NULL DEFAULT 'queued'
                    CHECK (status IN ('queued', 'training', 'ready', 'failed', 'stopped')),
    part            integer NOT NULL DEFAULT 0 CHECK (part >= 0),
    parts           integer NOT NULL DEFAULT 0 CHECK (parts >= part),
    -- [[seconds, how well], …], while it learns and after.
    curve           jsonb NOT NULL DEFAULT '[]',
    -- What was measured, once ready.
    report          jsonb,
    scene_file_id   uuid REFERENCES files(id) ON DELETE SET NULL,
    policy_file_id  uuid REFERENCES files(id) ON DELETE SET NULL,
    -- Why it failed: a code, whose text is in the app.
    error           text CHECK (length(error) <= 60),
    created_at      timestamptz NOT NULL DEFAULT now(),
    finished_at     timestamptz
);
CREATE INDEX robots_person_idx ON robots (user_id, created_at DESC);
-- One at a time for each person: it takes the server's processors for minutes.
CREATE UNIQUE INDEX robots_one_at_a_time ON robots (user_id) WHERE status IN ('queued', 'training');

ALTER TABLE robots ENABLE ROW LEVEL SECURITY;
CREATE POLICY robots_own ON robots FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON robots TO bragnan_app;

-- Their workshops go with them, as those of people do.
CREATE TRIGGER robots_removed AFTER DELETE ON robots
    FOR EACH ROW EXECUTE FUNCTION remove_workshop_home();
