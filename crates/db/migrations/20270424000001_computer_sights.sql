-- The last picture of a person's screen that a request looked at (ADR-0147): for the model that reads it, and
-- for its person to see what the assistant sees. One for each request, and none once the request ended.
-- Unlogged: nothing of it goes to the logs of the database, and losing it in a crash only means looking again.
CREATE UNLOGGED TABLE computer_sights (
    run_id      uuid PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    -- Of the order it answers: the words the model was given name it.
    id          uuid NOT NULL,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    computer_id uuid NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    -- A JPEG.
    picture     bytea NOT NULL CHECK (octet_length(picture) <= 3000000),
    width       integer NOT NULL CHECK (width > 0),
    height      integer NOT NULL CHECK (height > 0),
    seen_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX computer_sights_seen_idx ON computer_sights (seen_at);

ALTER TABLE computer_sights ENABLE ROW LEVEL SECURITY;
CREATE POLICY computer_sights_own ON computer_sights FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON computer_sights TO bragnan_app;

-- However a run ends (its worker, a cancellation, the stop button), nothing of it stays.
CREATE FUNCTION forget_computer_sights() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    DELETE FROM computer_sights WHERE run_id = NEW.id;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION forget_computer_sights() FROM PUBLIC;
CREATE TRIGGER runs_ended_forget_sights AFTER UPDATE OF status ON runs
    FOR EACH ROW WHEN (NEW.status IN ('succeeded', 'failed', 'cancelled') AND OLD.status <> NEW.status)
    EXECUTE FUNCTION forget_computer_sights();
