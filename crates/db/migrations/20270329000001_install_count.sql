-- The count of installations (ADR-0125): a number drawn for this only, never the instance's own id,
-- and when it was last sent. Nothing is sent until an administrator said yes.
CREATE TABLE install_count (
    singleton  boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    id         uuid NOT NULL DEFAULT gen_random_uuid(),
    sent_at    timestamptz,
    tried_at   timestamptz,
    -- Why the last try failed (`unreachable`, `refused`); NULL if it worked.
    failed     text
);
INSERT INTO install_count DEFAULT VALUES;
