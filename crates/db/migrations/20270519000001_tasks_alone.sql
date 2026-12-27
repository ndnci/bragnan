-- Tasks the assistant does by itself (ADR-0163): what somebody left to it, and where that stands. One for a task,
-- at most. A task that was left to it before this has none: nothing starts by surprise.
CREATE TABLE task_works (
    task_id       uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    -- Who left it: it works as them, with their role, their budget and their rules, never as somebody else.
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- As soon as it can, or on the day the task is due.
    start_on      text NOT NULL DEFAULT 'soon' CHECK (start_on IN ('soon', 'due')),
    -- `review`: it has finished, and waits for the person to read it.
    state         text NOT NULL DEFAULT 'waiting'
                  CHECK (state IN ('waiting', 'working', 'review', 'failed', 'stopped')),
    -- Why it still waits, or why it failed.
    reason        text CHECK (char_length(reason) <= 60),
    next_at       timestamptz NOT NULL DEFAULT now(),
    -- How many times in a row it could not be started.
    failures      smallint NOT NULL DEFAULT 0,
    run_id        uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- When it was left: what others change in the task since then is not done as this person.
    left_at       timestamptz NOT NULL DEFAULT now(),
    started_at    timestamptz,
    finished_at   timestamptz,
    FOREIGN KEY (tenant_id, workspace_id, task_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX task_works_waiting_idx ON task_works (next_at) WHERE state = 'waiting';
CREATE INDEX task_works_working_idx ON task_works (user_id) WHERE state = 'working';
CREATE INDEX task_works_run_idx ON task_works (run_id) WHERE run_id IS NOT NULL;

ALTER TABLE task_works ENABLE ROW LEVEL SECURITY;
CREATE POLICY task_works_read ON task_works FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
-- Only for oneself. Whoever may change the task may take it back from the assistant: that only stops it.
CREATE POLICY task_works_leave ON task_works FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND app_can_write(workspace_id));
CREATE POLICY task_works_change ON task_works FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id)
                AND (user_id = app_user() OR state = 'stopped'));
GRANT SELECT, INSERT, UPDATE ON task_works TO bragnan_app;

-- `task` is added to the list there is, whatever other migrations put in it.
DO $$
DECLARE
    known text;
BEGIN
    SELECT string_agg(quote_literal(m[1]), ', ') INTO STRICT known
      FROM pg_constraint c, regexp_matches(pg_get_constraintdef(c.oid), '''([a-z_]+)''', 'g') m
     WHERE c.conrelid = 'runs'::regclass AND c.conname = 'runs_trigger_check';
    ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
    EXECUTE format('ALTER TABLE runs ADD CONSTRAINT runs_trigger_check CHECK (trigger IN (%s, ''task''))', known);
END $$;
