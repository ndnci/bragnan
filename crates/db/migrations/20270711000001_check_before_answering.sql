-- A request that checks its answer before it gives it (ADR-0237).
ALTER TABLE runs ADD COLUMN self_check boolean NOT NULL DEFAULT false;

-- Where that check is: the points it goes by, how many corrections were made, and the best draft so far. Kept so that a server that
-- restarts goes on from there.
CREATE TABLE run_checks (
    run_id     uuid PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    state      jsonb NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE run_checks ENABLE ROW LEVEL SECURITY;
CREATE POLICY run_checks_owner ON run_checks FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE ON run_checks TO bragnan_app;

-- It is proposed under an answer too.
ALTER TABLE runs DROP CONSTRAINT runs_advice_check;
ALTER TABLE runs ADD CONSTRAINT runs_advice_check
    CHECK (advice IN ('think', 'compare', 'research', 'urgent', 'automate', 'check'));
