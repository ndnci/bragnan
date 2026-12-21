-- The answer being written, piece by piece: somebody who opens the request in the middle of it, or
-- comes back to it, gets what was written so far. Dropped once the answer is a message.
-- Unlogged: losing it in a crash of the database costs nothing more than that.

CREATE UNLOGGED TABLE run_writing (
    run_id    uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    -- How many characters come before this piece.
    at        integer NOT NULL,
    tenant_id uuid NOT NULL,
    text      text NOT NULL,
    PRIMARY KEY (run_id, at)
);

ALTER TABLE run_writing ENABLE ROW LEVEL SECURITY;
CREATE POLICY run_writing_owner ON run_writing FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id));
GRANT SELECT, DELETE ON run_writing TO bragnan_app;
