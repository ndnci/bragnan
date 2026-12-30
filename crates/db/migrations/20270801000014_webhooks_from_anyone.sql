-- Webhooks of services that sign in their own way, or not at all, and what arrived (ADR-0264).

-- How the caller proves itself: `address` is a secret at the end of the address, for services that sign nothing.
ALTER TABLE automation_webhook_keys
    ADD COLUMN scheme text NOT NULL DEFAULT 'bragnan'
        CHECK (scheme IN ('bragnan', 'standard', 'github', 'stripe', 'address'));
GRANT SELECT (scheme) ON automation_webhook_keys TO bragnan_app;

-- The last calls of each automation, accepted or refused: never what they said, which is in the run they started.
CREATE TABLE webhook_deliveries (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    automation_id  uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    outcome        text NOT NULL CHECK (outcome IN ('started', 'ping', 'test', 'repeated', 'unsigned', 'signature',
                                                    'late', 'too_large', 'too_many', 'paused')),
    -- What the service says happened (`push`, `invoice.paid`), when it says it.
    event          text,
    bytes          integer NOT NULL,
    -- The name it was sent to, when it is not the main address of this instance.
    host           text,
    run_id         uuid REFERENCES automation_runs(id) ON DELETE SET NULL,
    received_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX webhook_deliveries_last ON webhook_deliveries (automation_id, received_at DESC);
ALTER TABLE webhook_deliveries ENABLE ROW LEVEL SECURITY;
CREATE POLICY webhook_deliveries_owner ON webhook_deliveries FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT ON webhook_deliveries TO bragnan_app;
-- The list of calls on screen follows them.
CREATE TRIGGER webhook_deliveries_tell AFTER INSERT ON webhook_deliveries FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('automations');
