-- Fewer stops at a limit (ADR-0223).

ALTER TABLE runs
    -- How many times it went on by itself at a limit of the instance, as its person lets it.
    ADD COLUMN went_on smallint NOT NULL DEFAULT 0 CHECK (went_on >= 0),
    -- The limits that stopped it, once each, whatever happened next: three requests stopped by the same one
    -- are worth a better setting.
    ADD COLUMN limits_met text[] NOT NULL DEFAULT '{}';
CREATE INDEX runs_limits_met_idx ON runs (user_id, created_at) WHERE limits_met <> '{}';

ALTER TABLE habit_answers DROP CONSTRAINT habit_answers_kind_check;
ALTER TABLE habit_answers ADD CONSTRAINT habit_answers_kind_check
    CHECK (kind IN ('approval', 'notification', 'limit'));
