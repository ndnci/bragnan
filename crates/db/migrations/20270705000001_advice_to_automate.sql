-- Asked for nearly the same thing on several days, Bragnan proposes that it comes by itself (ADR-0230).
ALTER TABLE runs DROP CONSTRAINT runs_advice_check;
ALTER TABLE runs ADD CONSTRAINT runs_advice_check
    CHECK (advice IN ('think', 'compare', 'research', 'urgent', 'automate'));
