-- A message asked again in other words opens another version of the conversation from there (ADR-0199). Nothing is
-- replaced: a request belongs to the version it was asked in, and sees what was said before the two parted.
CREATE TABLE request_branches (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The version it parted from; none for the first one, which has no row here.
    parent_id     uuid REFERENCES request_branches(id) ON DELETE CASCADE,
    -- When the message asked again was sent: what came before it is shared.
    forked_at     timestamptz NOT NULL,
    -- That message's request, and the one that opens this version. Empty once deleted, or moved to another topic.
    first_run_id  uuid REFERENCES runs(id) ON DELETE SET NULL,
    run_id        uuid REFERENCES runs(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX request_branches_user_idx ON request_branches (user_id, forked_at);
CREATE INDEX request_branches_first_idx ON request_branches (first_run_id) WHERE first_run_id IS NOT NULL;
CREATE INDEX request_branches_run_idx ON request_branches (run_id) WHERE run_id IS NOT NULL;

ALTER TABLE request_branches ENABLE ROW LEVEL SECURITY;
CREATE POLICY request_branches_own ON request_branches FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON request_branches TO bragnan_app;

ALTER TABLE runs
    ADD COLUMN branch_id uuid REFERENCES request_branches(id) ON DELETE SET NULL,
    -- When the person went back to this version: the conversation goes on from there.
    ADD COLUMN chosen_at timestamptz;
CREATE INDEX runs_branch_idx ON runs (branch_id) WHERE branch_id IS NOT NULL;
