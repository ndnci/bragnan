-- The desktop app is a device of its own (ADR-0143).
ALTER TYPE session_kind ADD VALUE IF NOT EXISTS 'desktop';

-- The window of the desktop app has a web session that belongs to its device: it ends with it.
ALTER TABLE sessions ADD COLUMN device_session_id uuid REFERENCES sessions(id) ON DELETE CASCADE;
CREATE INDEX sessions_device_idx ON sessions (device_session_id) WHERE device_session_id IS NOT NULL;

-- What only the program that asked for the pairing can answer: the SHA-256 of its secret.
ALTER TABLE device_pairings ADD COLUMN challenge bytea CHECK (length(challenge) = 32);
