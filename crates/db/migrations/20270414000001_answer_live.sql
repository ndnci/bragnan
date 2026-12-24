-- What the views of an answer read from an API, and what its buttons may send (ADR-0138). One row per
-- view or button of a request, kept and removed with it.
CREATE TABLE answer_live (
    run_id        uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    -- SHA-256 of the view as it is written, or of the button and its view.
    part          bytea NOT NULL CHECK (octet_length(part) = 32),
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- The person said yes: to reading, when they want to be asked, or to where a button sends.
    approved_at   timestamptz,
    -- Seconds what was read is kept, and between two readings on screen (0: never by itself).
    keep_s        integer NOT NULL CHECK (keep_s BETWEEN 0 AND 604800),
    every_s       integer NOT NULL CHECK (every_s = 0 OR every_s BETWEEN 30 AND 86400),
    -- What the view shows, not what the API answered; none when it had nothing to show.
    data          jsonb,
    read_at       timestamptz,
    asked_at      timestamptz,
    -- Why the last reading failed, and how many in a row: the API is left alone longer each time.
    problem       text CHECK (char_length(problem) <= 40),
    failures      integer NOT NULL DEFAULT 0,
    PRIMARY KEY (run_id, part)
);

ALTER TABLE answer_live ENABLE ROW LEVEL SECURITY;
CREATE POLICY answer_live_owner ON answer_live FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE, DELETE ON answer_live TO bragnan_app;
