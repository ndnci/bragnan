-- Programs of automations that use Bragnan by themselves (ADR-0290): what a version may use, approved with it.
ALTER TABLE automation_scripts
    ADD COLUMN uses jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(uses) = 'array' AND jsonb_array_length(uses) <= 12);

-- What a program did is a request of its own, with a step for each use: Activity shows them like any other.
DO $$
DECLARE known text;
BEGIN
    SELECT string_agg(quote_literal(m[1]), ', ') INTO known
      FROM pg_constraint c, regexp_matches(pg_get_constraintdef(c.oid), '''([a-z_]+)''', 'g') AS m
     WHERE c.conrelid = 'runs'::regclass AND c.conname = 'runs_trigger_check';
    ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
    EXECUTE format('ALTER TABLE runs ADD CONSTRAINT runs_trigger_check CHECK (trigger IN (%s, ''program''))', known);
END $$;

-- And the history of the automation leads to it.
ALTER TABLE automation_runs ADD COLUMN used_run_id uuid REFERENCES runs(id) ON DELETE SET NULL;
CREATE INDEX automation_runs_used_idx ON automation_runs (used_run_id) WHERE used_run_id IS NOT NULL;
