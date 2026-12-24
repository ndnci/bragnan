-- What the assistant proposes to change (ADR-0140): a setting with its values, or a part of the server, shown
-- under its answer. The person accepts it, or asks who may. It takes the place of `feature_requests`
-- (ADR-0091), whose rows were the same thing for nine features only.
CREATE TABLE proposals (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The person's name when it was proposed: administrators do not always see every person's row.
    user_name   text NOT NULL DEFAULT '' CHECK (char_length(user_name) <= 200),
    -- The request it was proposed in.
    run_id      uuid REFERENCES runs(id) ON DELETE SET NULL,
    kind        text NOT NULL CHECK (kind IN ('feature', 'instance', 'personal', 'part')),
    -- The feature, the setting or the part, by its name in the code.
    target      text NOT NULL CHECK (char_length(target) BETWEEN 1 AND 64),
    -- What a role must cover to accept it; none for a setting of the person alone.
    capability  text CHECK (char_length(capability) <= 40),
    -- The values proposed, by field. Never a key or a password: the server refuses them.
    wanted      jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(wanted) = 'object'),
    -- What it is for.
    note        text NOT NULL DEFAULT '' CHECK (char_length(note) <= 500),
    -- The request had read content from outside (a web page, an email) before it was proposed.
    outside     boolean NOT NULL DEFAULT false,
    -- open: shown to the person. asked: sent to the administrators. Then accepted or declined; replaced: the
    -- assistant proposed other values since. What is on screen never changes under a click: new values are a
    -- new row.
    status      text NOT NULL DEFAULT 'open'
                CHECK (status IN ('open', 'asked', 'accepted', 'declined', 'replaced')),
    decided_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    decided_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'personal') = (capability IS NULL)),
    CHECK (kind <> 'personal' OR status <> 'asked')
);

INSERT INTO proposals (id, tenant_id, user_id, user_name, kind, target, capability, note, status,
                       decided_by, decided_at, created_at)
SELECT id, tenant_id, user_id, user_name, 'feature', feature,
       CASE WHEN feature IN ('code', 'voice') THEN 'server'
            WHEN feature IN ('search', 'chat_app') THEN 'connections'
            ELSE 'features' END,
       note, CASE status WHEN 'pending' THEN 'asked' ELSE status END, decided_by, decided_at, created_at
  FROM feature_requests;
DROP TABLE feature_requests;

-- One that waits for each person and thing.
CREATE UNIQUE INDEX proposals_waiting ON proposals (tenant_id, user_id, kind, target)
    WHERE status IN ('open', 'asked');
CREATE INDEX proposals_asked ON proposals (tenant_id, created_at) WHERE status = 'asked';
CREATE INDEX proposals_run ON proposals (run_id) WHERE run_id IS NOT NULL;

-- What nobody was asked goes with the request it was shown in.
CREATE FUNCTION forget_open_proposal() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
    SET search_path = public AS $$
BEGIN
    DELETE FROM proposals WHERE id = NEW.id;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION forget_open_proposal() FROM PUBLIC;
CREATE TRIGGER proposals_without_request AFTER UPDATE OF run_id ON proposals FOR EACH ROW
    WHEN (OLD.run_id IS NOT NULL AND NEW.run_id IS NULL AND NEW.status = 'open')
    EXECUTE FUNCTION forget_open_proposal();

ALTER TABLE proposals ENABLE ROW LEVEL SECURITY;
-- People see their own; what was sent to the administrators is for those whose role covers it.
CREATE POLICY proposals_read ON proposals FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant()
           AND (user_id = app_user() OR (status NOT IN ('open', 'replaced') AND capability IS NOT NULL AND app_can(capability))));
CREATE POLICY proposals_make ON proposals FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND status IN ('open', 'asked')
                AND decided_by IS NULL);
-- The person changes, sends and withdraws their own; they accept it only when their role covers it.
CREATE POLICY proposals_own ON proposals FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user() AND status IN ('open', 'asked'))
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND (status <> 'accepted' OR capability IS NULL OR app_can(capability)));
CREATE POLICY proposals_decide ON proposals FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND status = 'asked' AND capability IS NOT NULL AND app_can(capability))
    WITH CHECK (tenant_id = app_tenant() AND capability IS NOT NULL AND app_can(capability));
GRANT SELECT, INSERT, UPDATE ON proposals TO bragnan_app;
