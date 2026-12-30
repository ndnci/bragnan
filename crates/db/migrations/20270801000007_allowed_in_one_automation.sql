-- What an automation asks can be allowed for all its runs, and for nothing else (ADR-0268): a grant is about one request,
-- one automation, or all of them. It goes with the automation.
ALTER TABLE approval_grants
    ADD COLUMN automation_id uuid REFERENCES automations(id) ON DELETE CASCADE,
    ADD CONSTRAINT approval_grants_reach_check CHECK (automation_id IS NULL OR root_run_id IS NULL);
CREATE INDEX approval_grants_automation_idx ON approval_grants (automation_id) WHERE automation_id IS NOT NULL;

ALTER TABLE approvals
    DROP CONSTRAINT approvals_remember_check,
    ADD CONSTRAINT approvals_remember_check
        CHECK (remember IS NULL OR remember IN ('once', 'site', 'request', 'hour', 'day', 'automation', 'always'));
