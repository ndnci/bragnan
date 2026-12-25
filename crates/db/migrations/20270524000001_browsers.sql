-- The person's own browser (ADR-0169) is a computer that has only sites: its extension takes the same orders, signed
-- the same way, on a session of the same kind.
ALTER TABLE computers DROP CONSTRAINT computers_system_check;
ALTER TABLE computers ADD CONSTRAINT computers_system_check
    CHECK (system IN ('linux', 'macos', 'windows', 'browser'));
