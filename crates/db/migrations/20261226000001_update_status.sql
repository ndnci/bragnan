-- Update checks (H-003): what the last check of the signed release manifest found. System table:
-- no tenant data; only administrators see it, through the API.

CREATE TABLE update_status (
    singleton          boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    checked_at         timestamptz,
    -- Why the last check failed (`unreachable`, `bad_signature`, `invalid_manifest`); NULL if it worked.
    error              text,
    -- Releases newer than the running version on the configured channel, newest first, exactly as
    -- the verified manifest describes them.
    releases           jsonb NOT NULL DEFAULT '[]',
    -- The newest version administrators were already told about.
    notified_version   text
);
INSERT INTO update_status DEFAULT VALUES;
