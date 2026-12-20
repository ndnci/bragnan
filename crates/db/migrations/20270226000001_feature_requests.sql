-- People ask the administrators to turn on a feature of the code sandbox that is off (ADR-0091):
-- their assistant proposes it when a request needs one, or they ask from the Workshop screen.
CREATE TABLE feature_requests (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The person's name when they asked: administrators do not always see every person's row.
    user_name   text NOT NULL DEFAULT '' CHECK (char_length(user_name) <= 200),
    feature     text NOT NULL CHECK (feature IN ('code', 'internet', 'browser', 'app_builds', 'workshop')),
    -- What it is for, in words the person approved.
    note        text NOT NULL DEFAULT '' CHECK (char_length(note) <= 500),
    -- pending, then accepted (the feature is on) or declined.
    status      text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'declined')),
    decided_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    decided_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
-- One open request per person and feature.
CREATE UNIQUE INDEX feature_requests_open ON feature_requests (tenant_id, user_id, feature)
    WHERE status = 'pending';
CREATE INDEX feature_requests_pending ON feature_requests (tenant_id, created_at) WHERE status = 'pending';

ALTER TABLE feature_requests ENABLE ROW LEVEL SECURITY;
-- People make and read their own requests; only administrators decide them.
CREATE POLICY feature_requests_read ON feature_requests FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_is_instance_admin()));
CREATE POLICY feature_requests_ask ON feature_requests FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND status = 'pending' AND decided_by IS NULL);
CREATE POLICY feature_requests_decide ON feature_requests FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE ON feature_requests TO bragnan_app;
