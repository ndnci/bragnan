-- Sign-ins an automation may use without asking (ADR-0043): one saved login on one site, given
-- by its owner on screen. No tool writes here: what the model writes never widens its own scope.
CREATE TABLE automation_sign_ins (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    automation_id  uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    secret_id      uuid NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
    site           text NOT NULL CHECK (char_length(site) BETWEEN 1 AND 253),
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (automation_id, secret_id, site)
);
CREATE INDEX automation_sign_ins_user_idx ON automation_sign_ins (user_id);

ALTER TABLE automation_sign_ins ENABLE ROW LEVEL SECURITY;
CREATE POLICY automation_sign_ins_own ON automation_sign_ins FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

GRANT SELECT, INSERT, DELETE ON automation_sign_ins TO bragnan_app;
