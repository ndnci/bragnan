-- Requests of one person that work together (ADR-0173): they tell each other what they found, wait for one
-- another and hand work over.
-- `request`: another request of the person asked for it. Its words are the assistant's, never the person's.
-- It is added to the list there is, whatever other migrations put in it.
DO $$
DECLARE
    known text;
BEGIN
    SELECT string_agg(quote_literal(m[1]), ', ') INTO STRICT known
      FROM pg_constraint c, regexp_matches(pg_get_constraintdef(c.oid), '''([a-z_]+)''', 'g') m
     WHERE c.conrelid = 'runs'::regclass AND c.conname = 'runs_trigger_check';
    ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
    EXECUTE format('ALTER TABLE runs ADD CONSTRAINT runs_trigger_check CHECK (trigger IN (%s, ''request''))', known);
END $$;
ALTER TABLE runs
    -- The request that handed this one over. Neither is a foreign key: what was deleted is not found any more.
    ADD COLUMN handed_by uuid,
    -- The request whose result this one waits for, paused.
    ADD COLUMN waits_for uuid,
    -- Until when; it stays once the wait is over, until the request read how it ended.
    ADD COLUMN waits_until timestamptz;
CREATE INDEX runs_waits_for_idx ON runs (waits_for) WHERE waits_for IS NOT NULL;

-- What a request read from another one: a message, the work it was handed, or a result it waited for.
CREATE TABLE run_words (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    run_id      uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    from_run_id uuid NOT NULL,
    kind        text NOT NULL CHECK (kind IN ('message', 'task', 'result')),
    -- The one that wrote them had read outside content: the one that reads them did too.
    outside     boolean NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX run_words_run_idx ON run_words (run_id);
CREATE INDEX run_words_from_idx ON run_words (from_run_id);
ALTER TABLE run_words ENABLE ROW LEVEL SECURITY;
CREATE POLICY run_words_own ON run_words FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE, DELETE ON run_words TO bragnan_app;
