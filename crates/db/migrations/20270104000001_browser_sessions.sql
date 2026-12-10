-- Browser sessions (BR-001/BR-002, ADR-0028, ADR-0029): the run's browser in the code sandbox, so
-- that any worker can drive it and the person can watch it live and take over. One row per run;
-- the controller closes idle sessions on its own, a row whose session is gone is removed on the
-- next use.
CREATE TABLE browser_sessions (
    run_id        uuid PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The controller's session (hexadecimal, as it gives it).
    session_id    text NOT NULL CHECK (session_id ~ '^[0-9a-f]{1,64}$'),
    -- Who drives the page: the agent, or the person (who took over in the live view, until
    -- control_until; the lock lapses on its own).
    control       text NOT NULL DEFAULT 'agent' CHECK (control IN ('agent', 'person')),
    control_until timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    -- Last use by the agent or the person (watching alone does not count).
    used_at       timestamptz NOT NULL DEFAULT now(),
    CHECK ((control = 'person') = (control_until IS NOT NULL))
);
CREATE INDEX browser_sessions_user_idx ON browser_sessions (user_id, used_at);

ALTER TABLE browser_sessions ENABLE ROW LEVEL SECURITY;
CREATE POLICY browser_sessions_own ON browser_sessions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON browser_sessions TO bragnan_app;
