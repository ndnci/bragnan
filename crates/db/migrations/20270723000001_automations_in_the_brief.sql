-- An automation told in the morning brief of its person (ADR-0250): true, always on the days both come; false, always on its
-- own; nothing, as the brief says for what comes around its time.
ALTER TABLE automations ADD COLUMN in_brief boolean;
GRANT UPDATE (in_brief) ON automations TO bragnan_app;
ALTER TABLE automation_runs DROP CONSTRAINT automation_runs_ending_check;
-- `with_brief`: done by the request of the brief, which tells it and counts its cost.
ALTER TABLE automation_runs ADD CONSTRAINT automation_runs_ending_check
    CHECK (ending IN ('nothing', 'notify', 'wake', 'with_brief'));
