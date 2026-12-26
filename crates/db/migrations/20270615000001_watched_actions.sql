-- Actions looked at once more, secrets on their way out and texts made to steer the assistant (ADR-0195, ADR-0196).
ALTER TABLE approvals
    DROP CONSTRAINT approvals_reason_check,
    ADD CONSTRAINT approvals_reason_check
        CHECK (reason IN ('outside_content', 'unknown_address', 'secret', 'trap', 'second_opinion')),
    -- What it would send (`secret`), or why it does not fit what was asked (`second_opinion`).
    ADD COLUMN reason_detail text CHECK (char_length(reason_detail) BETWEEN 1 AND 500);
