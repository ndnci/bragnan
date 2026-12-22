-- An answer to an approval can cover the same kind of request (ADR-0117): for the rest of the request,
-- for a time, or for good. A rule of the tool itself stays in `tool_policies`; this is what the rule
-- does not say: opening addresses nobody gave, and sending something out after reading from outside.

CREATE TABLE approval_grants (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- `addresses`, or `tool:<name>`.
    kind         text NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 300),
    -- The request it counts for, with its helpers; absent: every request.
    root_run_id  uuid REFERENCES runs(id) ON DELETE CASCADE,
    expires_at   timestamptz,
    revoked_at   timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX approval_grants_active_idx ON approval_grants (tenant_id, user_id, kind) WHERE revoked_at IS NULL;
CREATE INDEX approval_grants_run_idx ON approval_grants (root_run_id) WHERE root_run_id IS NOT NULL;

ALTER TABLE approval_grants ENABLE ROW LEVEL SECURITY;
CREATE POLICY approval_grants_owner ON approval_grants FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON approval_grants TO bragnan_app;

-- Requests asked at the same time share the id of the first one: one card, one answer.
ALTER TABLE approvals
    ADD COLUMN batch_id uuid,
    -- The request keeps asking for addresses, and has no way to search the web.
    ADD COLUMN search_missing boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT approvals_remember_check,
    ADD CONSTRAINT approvals_remember_check
        CHECK (remember IS NULL OR remember IN ('once', 'request', 'hour', 'day', 'always')
               OR (remember = 'site' AND site IS NOT NULL));
CREATE INDEX approvals_batch_idx ON approvals (batch_id) WHERE batch_id IS NOT NULL;
