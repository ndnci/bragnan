-- The server is about to stop, for an update or a restart: workers end what they have in hand and
-- take nothing more, and screens say what is going on. The installer writes the row; the worker
-- that starts afterwards deletes it. `until` ends it all the same if neither comes back.
CREATE TABLE maintenance (
    singleton   boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    kind        text NOT NULL CHECK (kind IN ('update', 'restart', 'reboot')),
    -- The version that comes, for an update.
    version     text CHECK (length(version) <= 64),
    started_at  timestamptz NOT NULL DEFAULT now(),
    until       timestamptz NOT NULL
);

-- Updates that install themselves (ADR-0121). Instances that were already there are told first, and
-- nothing happens in the day that follows; a new one says so when it is installed.
ALTER TABLE update_status
    ADD COLUMN auto_told_at  timestamptz,
    -- The last one started by itself, until its outcome was told.
    ADD COLUMN auto_version  text CHECK (length(auto_version) <= 64),
    ADD COLUMN auto_at       timestamptz,
    -- A version that did not work here is not tried again by itself.
    ADD COLUMN auto_failed   text CHECK (length(auto_failed) <= 64);
UPDATE update_status SET auto_told_at = now() WHERE NOT EXISTS (SELECT 1 FROM users);
