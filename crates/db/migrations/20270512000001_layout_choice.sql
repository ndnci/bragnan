-- Which arrangement of the home screen suits what a person describes (ADR-0156): a private request of its own,
-- for a wide screen or for a phone.
ALTER TABLE runs DROP CONSTRAINT runs_purpose_check;
ALTER TABLE runs ADD CONSTRAINT runs_purpose_check
    CHECK (purpose IN ('find', 'introduction', 'layout', 'layout_phone'));
