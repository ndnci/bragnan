-- What an automation asks can also be allowed in every automation of the person, those to come included, and not in their
-- own requests (ADR-0268).
ALTER TABLE approval_grants
    ADD COLUMN automations boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT approval_grants_reach_check,
    ADD CONSTRAINT approval_grants_reach_check CHECK (num_nonnulls(automation_id, root_run_id) + automations::int <= 1);

ALTER TABLE approvals
    DROP CONSTRAINT approvals_remember_check,
    ADD CONSTRAINT approvals_remember_check
        CHECK (remember IS NULL
               OR remember IN ('once', 'site', 'request', 'hour', 'day', 'automation', 'automations', 'always'));
