-- Goals the assistant keeps at (ADR-0193): it goes on by itself in the conversation, one turn after the other. After
-- each one a short check says whether the goal is reached. Never without an end: the turns are counted.
CREATE TABLE goals (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id    uuid NOT NULL,
    -- It works as them, with their role, their budget and their rules, never as somebody else.
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Where its turns are; none until the first one has begun.
    conversation_id uuid REFERENCES conversations(id) ON DELETE CASCADE,
    goal            text NOT NULL CHECK (char_length(goal) BETWEEN 1 AND 2000),
    -- How it is known to be reached, in the words of the person.
    done_when       text CHECK (char_length(done_when) BETWEEN 1 AND 2000),
    -- `waiting`: its next turn is to begin. `checking`: a turn has ended, and is being read.
    state           text NOT NULL DEFAULT 'waiting'
                    CHECK (state IN ('waiting', 'working', 'checking', 'paused', 'reached', 'stopped')),
    -- Why it still waits, or why it is paused.
    reason          text CHECK (char_length(reason) <= 60),
    -- What the last check said, in the language of the person.
    note            text CHECK (char_length(note) <= 1000),
    max_turns       smallint NOT NULL CHECK (max_turns BETWEEN 1 AND 50),
    turns           smallint NOT NULL DEFAULT 0,
    -- When it can go on; for a check, when it is given up.
    next_at         timestamptz NOT NULL DEFAULT now(),
    -- How many times in a row a turn could not be started.
    failures        smallint NOT NULL DEFAULT 0,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    finished_at     timestamptz,
    UNIQUE (tenant_id, id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX goals_user_idx ON goals (user_id, created_at DESC);
CREATE INDEX goals_open_idx ON goals (state, next_at) WHERE state IN ('waiting', 'working', 'checking');
-- A conversation goes towards one goal at a time.
CREATE UNIQUE INDEX goals_conversation_idx ON goals (conversation_id)
    WHERE state IN ('waiting', 'working', 'checking', 'paused');

-- The requests made for a goal, in order, and what the check said of each.
CREATE TABLE goal_turns (
    goal_id    uuid NOT NULL,
    tenant_id  uuid NOT NULL,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    turn       smallint NOT NULL,
    run_id     uuid REFERENCES runs(id) ON DELETE SET NULL,
    verdict    text CHECK (verdict IN ('reached', 'go_on', 'needs_person')),
    note       text CHECK (char_length(note) <= 1000),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (goal_id, turn),
    FOREIGN KEY (tenant_id, goal_id) REFERENCES goals(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX goal_turns_run_idx ON goal_turns (run_id) WHERE run_id IS NOT NULL;

ALTER TABLE goals ENABLE ROW LEVEL SECURITY;
CREATE POLICY goals_own ON goals FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON goals TO bragnan_app;
ALTER TABLE goal_turns ENABLE ROW LEVEL SECURITY;
CREATE POLICY goal_turns_own ON goal_turns FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON goal_turns TO bragnan_app;

-- `goal` is added to the list there is, whatever other migrations put in it.
DO $$
DECLARE
    known text;
BEGIN
    SELECT string_agg(quote_literal(m[1]), ', ') INTO STRICT known
      FROM pg_constraint c, regexp_matches(pg_get_constraintdef(c.oid), '''([a-z_]+)''', 'g') m
     WHERE c.conrelid = 'runs'::regclass AND c.conname = 'runs_trigger_check';
    ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
    EXECUTE format('ALTER TABLE runs ADD CONSTRAINT runs_trigger_check CHECK (trigger IN (%s, ''goal''))', known);
END $$;
