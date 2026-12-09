-- App registries (ADR-0020).
--
-- Reading registries: app_registry_state keeps, per configured registry, the last verified index
-- (and its serial, so an older index is never accepted again). Packages added from a registry
-- remember which one in app_packages.registry.
--
-- Serving a registry: people submit signed packages (registry_submissions); automatic checks run
-- at once; administrators review, publish, reject or unpublish. registry_index holds the signed
-- index exactly as served, rebuilt in the same transaction as every publish or unpublish.

CREATE TABLE app_registry_state (
    url         text PRIMARY KEY,
    -- The last verified index (NULL until one was read) and its serial.
    name        text,
    serial      bigint,
    index       jsonb,
    fetched_at  timestamptz,
    -- Why the last refresh failed (`unreachable`, `bad_signature`, `invalid_index`, `stale_index`).
    error       text,
    checked_at  timestamptz
);

ALTER TABLE app_registry_state ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_registry_state_admin ON app_registry_state FOR ALL TO bragnan_app
    USING (app_is_instance_admin()) WITH CHECK (app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_registry_state TO bragnan_app;

ALTER TABLE app_packages ADD COLUMN registry text;
ALTER TABLE app_packages ADD CONSTRAINT app_packages_registry_source
    CHECK ((source = 'registry') = (registry IS NOT NULL));

CREATE TABLE registry_submissions (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    submitted_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    app_id        text NOT NULL CHECK (char_length(app_id) BETWEEN 3 AND 100),
    version       text NOT NULL CHECK (char_length(version) BETWEEN 5 AND 64),
    checksum      text NOT NULL CHECK (checksum ~ '^[0-9a-f]{64}$'),
    -- Publisher key that signed the package (unsigned packages fail the checks).
    signer        text,
    manifest      jsonb NOT NULL,
    bytes         bytea NOT NULL,
    size          bigint NOT NULL CHECK (size > 0),
    -- What the submitter tells the reviewers (what changed, how to try it).
    notes         text NOT NULL DEFAULT '' CHECK (char_length(notes) <= 4000),
    -- Automatic checks: [{"code", "status": "pass" | "warn" | "fail", "detail"}].
    checks        jsonb NOT NULL,
    -- pending: waiting for review; published: in the index; rejected: by a reviewer or by the
    -- automatic checks (reviewed_by NULL); withdrawn: by the submitter; unpublished: removed
    -- from the index after publication.
    status        text NOT NULL CHECK (status IN ('pending', 'published', 'rejected', 'withdrawn', 'unpublished')),
    -- Why it was rejected or unpublished (shown to the submitter).
    reason        text CHECK (char_length(reason) <= 1000),
    reviewed_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    reviewed_at   timestamptz,
    published_at  timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (status NOT IN ('rejected', 'unpublished') OR reason IS NOT NULL),
    CHECK ((status IN ('published', 'unpublished')) = (published_at IS NOT NULL))
);
-- One live submission per version: a rejected or withdrawn one can be submitted again.
CREATE UNIQUE INDEX registry_submissions_live ON registry_submissions (app_id, version)
    WHERE status IN ('pending', 'published');
CREATE INDEX registry_submissions_status ON registry_submissions (status, created_at);
CREATE INDEX registry_submissions_app ON registry_submissions (app_id);

ALTER TABLE registry_submissions ENABLE ROW LEVEL SECURITY;
-- Submitters see their own submissions; administrators (the reviewers) see and decide all.
CREATE POLICY registry_submissions_read ON registry_submissions FOR SELECT TO bragnan_app
    USING ((tenant_id = app_tenant() AND submitted_by = app_user()) OR app_is_instance_admin());
CREATE POLICY registry_submissions_submit ON registry_submissions FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND submitted_by = app_user()
                AND status IN ('pending', 'rejected') AND reviewed_by IS NULL AND published_at IS NULL);
CREATE POLICY registry_submissions_review ON registry_submissions FOR UPDATE TO bragnan_app
    USING (app_is_instance_admin()) WITH CHECK (app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE ON registry_submissions TO bragnan_app;

-- A submitter withdraws a submission still waiting for review (they cannot update rows).
CREATE FUNCTION app_registry_withdraw(p_id uuid) RETURNS boolean
LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path = public AS $$
    WITH w AS (
        UPDATE registry_submissions SET status = 'withdrawn'
        WHERE id = p_id AND tenant_id = app_tenant() AND submitted_by = app_user() AND status = 'pending'
        RETURNING 1
    )
    SELECT EXISTS (SELECT 1 FROM w)
$$;
REVOKE ALL ON FUNCTION app_registry_withdraw(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_registry_withdraw(uuid) TO bragnan_app;

CREATE TABLE registry_index (
    singleton   boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    serial      bigint NOT NULL CHECK (serial > 0),
    -- The exact bytes served as index.json, and their Ed25519 signature (base64).
    body        bytea NOT NULL,
    signature   text NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE registry_index ENABLE ROW LEVEL SECURITY;
CREATE POLICY registry_index_admin ON registry_index FOR ALL TO bragnan_app
    USING (app_is_instance_admin()) WITH CHECK (app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE ON registry_index TO bragnan_app;
