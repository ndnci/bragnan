-- The person accepts beforehand what the assistant does in a conversation (ADR-0283).
ALTER TABLE conversations ADD COLUMN accept_all boolean NOT NULL DEFAULT false;

-- What was accepted that way stays written like any other answer.
ALTER TABLE approvals
    DROP CONSTRAINT approvals_remember_check,
    ADD CONSTRAINT approvals_remember_check
        CHECK (remember IS NULL
               OR remember IN ('once', 'site', 'request', 'hour', 'day', 'automation', 'automations', 'always',
                               'conversation'));
