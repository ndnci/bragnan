-- A request that cannot wait (ADR-0172): the person's other requests stop where they are, and go on once it is done.
ALTER TABLE runs
    ADD COLUMN urgent boolean NOT NULL DEFAULT false,
    -- The urgent request this one lets go first. Not a foreign key: a request whose urgent one was deleted is
    -- found by its value, and goes on.
    ADD COLUMN gives_way_to uuid,
    -- The person made it go on all the same: it never gives way again.
    ADD COLUMN keeps_going boolean NOT NULL DEFAULT false;
CREATE INDEX runs_gives_way_idx ON runs (gives_way_to) WHERE gives_way_to IS NOT NULL;

-- A request that is taken up again has one job, not a second one beside a job that had not begun.
CREATE FUNCTION forget_waiting_run_jobs(p_run uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    scoped_tenant text := current_setting('app.tenant_id', true);
BEGIN
    DELETE FROM jobs
    WHERE status = 'queued' AND kind = 'agent.run' AND payload->>'run_id' = p_run::text
      AND (coalesce(scoped_tenant, '') = '' OR tenant_id = scoped_tenant::uuid);
END $$;
REVOKE ALL ON FUNCTION forget_waiting_run_jobs(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION forget_waiting_run_jobs(uuid) TO bragnan_app;
