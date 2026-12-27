-- What an administrator decided to leave as it is, and what administrators were told of (ADR-0198). One row for each
-- check of the instance's security that somebody answered or was told about.
CREATE TABLE security_checks (
    -- The check's id in Health.
    id           text PRIMARY KEY CHECK (char_length(id) <= 60),
    -- What was found when it was accepted: once something else is found, it is shown again.
    accepted     jsonb,
    accepted_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    accepted_at  timestamptz,
    -- What the last message to administrators was about: the same thing is said once.
    told         jsonb
);

-- Read and written on the owner's connection only.
ALTER TABLE security_checks ENABLE ROW LEVEL SECURITY;
