-- What a request proposed the person under its answer, or beside their message (ADR-0230), and whether they took it. Five in a row
-- that nobody took, and nothing is proposed for a month.
ALTER TABLE runs
    ADD COLUMN advice text CHECK (advice IN ('think', 'compare', 'research', 'urgent')),
    ADD COLUMN advice_taken boolean NOT NULL DEFAULT false;
CREATE INDEX runs_advice ON runs (user_id, created_at DESC) WHERE advice IS NOT NULL;
