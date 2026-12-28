-- Programs of automations beside the workshop (ADR-0234): with the software their person installed there, files of
-- their own that stay, and up to half an hour.
ALTER TABLE automation_scripts
    ADD COLUMN place text NOT NULL DEFAULT 'sandbox' CHECK (place IN ('sandbox', 'workshop')),
    ADD COLUMN minutes smallint NOT NULL DEFAULT 1 CHECK (minutes BETWEEN 1 AND 30),
    ADD CONSTRAINT automation_scripts_minutes CHECK (place = 'workshop' OR minutes = 1);

-- A run whose program has a job of its own: it waits for it, then runs in it.
ALTER TABLE automation_runs ADD COLUMN apart text CHECK (apart IN ('waiting', 'running'));

-- The files of a program go with its automation, as the home of a workshop goes with its person.
CREATE FUNCTION remove_program_home() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    INSERT INTO workshop_removals (workshop_id) VALUES (OLD.id) ON CONFLICT DO NOTHING;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION remove_program_home() FROM PUBLIC;
CREATE TRIGGER automations_removed AFTER DELETE ON automations
    FOR EACH ROW WHEN (OLD.action = 'script') EXECUTE FUNCTION remove_program_home();
