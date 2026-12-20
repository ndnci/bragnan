-- How a person likes the app to show things (ADR-0092), kept with the account so that every device
-- shows them alike. The server reads and writes known keys only (bragnan_identity::preferences).
ALTER TABLE users ADD COLUMN preferences jsonb NOT NULL DEFAULT '{}'
    CHECK (jsonb_typeof(preferences) = 'object' AND octet_length(preferences::text) <= 4096);

GRANT UPDATE (preferences) ON users TO bragnan_app;
