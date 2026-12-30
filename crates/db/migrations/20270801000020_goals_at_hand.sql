-- A goal can be proposed under an answer (ADR-0230, ADR-0193).
ALTER TABLE runs DROP CONSTRAINT runs_advice_check;
ALTER TABLE runs ADD CONSTRAINT runs_advice_check
    CHECK (advice IN ('think', 'compare', 'research', 'urgent', 'automate', 'check', 'goal'));
