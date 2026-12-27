-- Automations looked after (ADR-0194): what Bragnan proposes to change in one, and the programs it repairs.

-- Paused because it kept failing, not by its owner: accepting a repair starts it again.
ALTER TABLE automations ADD COLUMN gave_up boolean NOT NULL DEFAULT false;
-- When it was last looked over.
ALTER TABLE automations ADD COLUMN care_at timestamptz;
GRANT UPDATE (gave_up, care_at) ON automations TO bragnan_app;
-- An answer that says that nothing is new is kept in the history, and nobody is told.
GRANT UPDATE (ending) ON automation_runs TO bragnan_app;

-- Why there is this version, when nobody asked for it.
ALTER TABLE automation_scripts ADD COLUMN reason text CHECK (char_length(reason) BETWEEN 1 AND 500);

CREATE TABLE automation_proposals (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    automation_id  uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    -- A code of the apps: a better request or schedule, or a list of tasks that is gone.
    why            text NOT NULL CHECK (why IN ('better', 'list_gone')),
    -- The assistant's own sentence.
    reason         text CHECK (char_length(reason) BETWEEN 1 AND 500),
    -- What changes, as it was then and as it would be.
    before         jsonb NOT NULL CHECK (jsonb_typeof(before) = 'object'),
    after          jsonb NOT NULL CHECK (jsonb_typeof(after) = 'object'),
    status         text NOT NULL DEFAULT 'proposed' CHECK (status IN ('proposed', 'accepted', 'refused', 'outdated')),
    created_at     timestamptz NOT NULL DEFAULT now(),
    decided_at     timestamptz
);
-- One at a time.
CREATE UNIQUE INDEX automation_proposals_waiting_idx ON automation_proposals (automation_id) WHERE status = 'proposed';
CREATE INDEX automation_proposals_automation_idx ON automation_proposals (automation_id, created_at DESC);

ALTER TABLE automation_proposals ENABLE ROW LEVEL SECURITY;
CREATE POLICY automation_proposals_own ON automation_proposals FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM automations a WHERE a.id = automation_id AND a.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE, DELETE ON automation_proposals TO bragnan_app;
