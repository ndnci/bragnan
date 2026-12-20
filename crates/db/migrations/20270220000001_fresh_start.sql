-- A run that went round in circles gets one fresh start, on the performance models when it has
-- some (ADR-0085): `stuck`, next to why a run moves to them for code (ADR-0076).
ALTER TABLE runs
    DROP CONSTRAINT runs_performance_reason_check,
    ADD CONSTRAINT runs_performance_reason_check
        CHECK (performance_reason IN ('writes_code', 'code_helper', 'stuck'));
