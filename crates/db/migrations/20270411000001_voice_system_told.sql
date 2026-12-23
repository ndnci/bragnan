-- The recognition of a browser or of a phone (the `system` mode) may send what is said to its vendor. Each
-- person reads it once, the first time they dictate, and not on every device: this is when they did.
ALTER TABLE voice_settings ADD COLUMN system_told_at timestamptz;
