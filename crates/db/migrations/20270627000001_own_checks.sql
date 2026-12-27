-- Checks people write themselves (ADR-0212): a few lines of JavaScript that run before an action of the assistant, and
-- can have it ask or refuse it, or after it, and can change what it brought back. One of the instance is for everyone
-- (user_id is null); one of a member is for their own requests only and nobody else sees it.
CREATE TABLE own_checks (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid REFERENCES users(id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    code        text NOT NULL CHECK (char_length(code) BETWEEN 1 AND 20000),
    -- The tools it looks at; none: all of them.
    tools       text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tools) <= 60),
    enabled     boolean NOT NULL DEFAULT true,
    -- What its program has, read when it was saved: nothing is started for what is not there.
    has_before  boolean NOT NULL,
    has_after   boolean NOT NULL,
    -- Why it last did not work: `time`, `memory` or `error`; with the words of the program for a member's own only.
    problem     text CHECK (problem IN ('time', 'memory', 'error')),
    problem_said text CHECK (char_length(problem_said) <= 300),
    problem_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (has_before OR has_after),
    CHECK (problem_said IS NULL OR user_id IS NOT NULL)
);
CREATE INDEX own_checks_user_idx ON own_checks (tenant_id, user_id);

ALTER TABLE own_checks ENABLE ROW LEVEL SECURITY;
-- Everyone's requests go through those of the instance, and people know that they are there.
CREATE POLICY own_checks_read ON own_checks FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR user_id IS NULL));
CREATE POLICY own_checks_insert ON own_checks FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('features'))));
CREATE POLICY own_checks_update ON own_checks FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('features'))))
    WITH CHECK (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('features'))));
CREATE POLICY own_checks_delete ON own_checks FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('features'))));
GRANT SELECT, INSERT, UPDATE, DELETE ON own_checks TO bragnan_app;

-- One of the instance that does not work in a member's request says so to the administrators, and nothing else of it:
-- the words of the program may hold what the member asked.
CREATE FUNCTION own_check_failed(p_id uuid, p_problem text, p_said text) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    UPDATE own_checks
       SET problem = p_problem, problem_at = now(),
           problem_said = CASE WHEN user_id IS NULL THEN NULL ELSE left(p_said, 300) END
     WHERE id = p_id AND tenant_id = app_tenant() AND (user_id = app_user() OR user_id IS NULL);
$$;
REVOKE ALL ON FUNCTION own_check_failed(uuid, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION own_check_failed(uuid, text, text) TO bragnan_app;

-- Two more reasons to ask, added to the list there is, whatever other migrations put in it.
DO $$
DECLARE
    known text;
BEGIN
    SELECT string_agg(quote_literal(m[1]), ', ') INTO STRICT known
      FROM pg_constraint c, regexp_matches(pg_get_constraintdef(c.oid), '''([a-z_]+)''', 'g') m
     WHERE c.conrelid = 'approvals'::regclass AND c.conname = 'approvals_reason_check';
    ALTER TABLE approvals DROP CONSTRAINT approvals_reason_check;
    EXECUTE format(
        'ALTER TABLE approvals ADD CONSTRAINT approvals_reason_check CHECK (reason IN (%s, ''own_check'', ''own_check_failed''))',
        known);
END $$;
