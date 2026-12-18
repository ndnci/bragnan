-- The Apps screen (ADR-0065): who may bring an app from the catalog onto the instance, what
-- members asked for, and what people published to the catalog.
--
-- Installing an app the instance does not have yet means downloading it from the catalog into
-- app_packages, then installing it for the person. Administrators always may; members only when an
-- administrator allows it, and up to a number of apps per workspace (the tenant). An app already on
-- the instance is installed by each person for themselves, as before (app_installs): nothing one
-- person installs reaches anyone else.

ALTER TABLE instance_settings
    ADD COLUMN apps_members_install boolean NOT NULL DEFAULT false,
    ADD COLUMN apps_member_limit integer NOT NULL DEFAULT 10
        CHECK (apps_member_limit BETWEEN 0 AND 1000);

CREATE FUNCTION set_app_install_policy(p_members boolean, p_limit integer)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change who installs apps' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
    SET apps_members_install = p_members, apps_member_limit = p_limit, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_app_install_policy(boolean, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_app_install_policy(boolean, integer) TO bragnan_app;

-- How many apps members of the caller's workspace brought from the catalog (administrators'
-- downloads do not count).
CREATE FUNCTION app_member_apps() RETURNS integer
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT count(DISTINCT p.app_id)::integer
    FROM app_packages p JOIN users u ON u.id = p.added_by
    WHERE p.owner IS NULL AND p.source = 'registry'
      AND u.tenant_id = app_tenant() AND NOT u.is_instance_admin
$$;
REVOKE ALL ON FUNCTION app_member_apps() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_member_apps() TO bragnan_app;

-- A member brings a catalog package onto the instance. The policy and the limit are checked here,
-- in the same statement as the insert, so no client can go around them. The caller verified the
-- package against the catalog's attestation. Returns false when this exact package is already
-- there.
CREATE FUNCTION app_member_add_package(
    p_checksum text, p_app_id text, p_version text, p_manifest jsonb, p_signer text,
    p_registry text, p_bytes bytea, p_size bigint
) RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public AS $$
DECLARE
    s instance_settings%ROWTYPE;
    already boolean;
BEGIN
    IF app_user() IS NULL THEN
        RAISE EXCEPTION 'no user' USING ERRCODE = '42501';
    END IF;
    SELECT * INTO s FROM instance_settings;
    IF NOT s.apps_members_install THEN
        RAISE EXCEPTION 'members_cannot_install' USING ERRCODE = 'P0001';
    END IF;
    IF EXISTS (SELECT 1 FROM app_blocks WHERE app_id = p_app_id OR checksum = p_checksum OR signer = p_signer) THEN
        RAISE EXCEPTION 'blocked' USING ERRCODE = 'P0001';
    END IF;
    IF EXISTS (SELECT 1 FROM app_packages WHERE checksum = p_checksum) THEN
        RETURN false;
    END IF;
    SELECT EXISTS (SELECT 1 FROM app_packages WHERE app_id = p_app_id AND owner IS NULL) INTO already;
    -- A new version of an app already on the instance is not one more app.
    IF NOT already AND app_member_apps() >= s.apps_member_limit THEN
        RAISE EXCEPTION 'member_app_limit' USING ERRCODE = 'P0001';
    END IF;
    INSERT INTO app_packages (checksum, app_id, version, manifest, signer, trusted, source, registry, bytes, size, added_by)
    VALUES (p_checksum, p_app_id, p_version, p_manifest, p_signer, true, 'registry', p_registry, p_bytes, p_size, app_user());
    RETURN true;
END $$;
REVOKE ALL ON FUNCTION app_member_add_package(text, text, text, jsonb, text, text, bytea, bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_member_add_package(text, text, text, jsonb, text, text, bytea, bigint) TO bragnan_app;

-- A member asks the administrators for an app they may not install themselves.
CREATE TABLE app_requests (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    app_id      text NOT NULL CHECK (char_length(app_id) BETWEEN 3 AND 100),
    -- The member's name when they asked: administrators do not always see every person's row.
    user_name   text NOT NULL DEFAULT '' CHECK (char_length(user_name) <= 200),
    -- What the member tells the administrators (why they need it).
    note        text NOT NULL DEFAULT '' CHECK (char_length(note) <= 500),
    -- pending, then installed (an administrator brought it onto the instance) or declined.
    status      text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'installed', 'declined')),
    decided_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    decided_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
-- One open request per person and app.
CREATE UNIQUE INDEX app_requests_open ON app_requests (tenant_id, user_id, app_id) WHERE status = 'pending';
CREATE INDEX app_requests_app ON app_requests (tenant_id, app_id) WHERE status = 'pending';

ALTER TABLE app_requests ENABLE ROW LEVEL SECURITY;
-- People see and make their own requests; the workspace's administrators see and decide them all.
CREATE POLICY app_requests_own ON app_requests FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND status = 'pending' AND decided_by IS NULL);
CREATE POLICY app_requests_admin ON app_requests FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_requests TO bragnan_app;

-- What a person sent to the catalog from one of their drafts, and where its review stands.
CREATE TABLE app_publications (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    draft_id    uuid REFERENCES app_drafts(id) ON DELETE SET NULL,
    app_id      text NOT NULL CHECK (char_length(app_id) BETWEEN 3 AND 100),
    version     text NOT NULL CHECK (char_length(version) BETWEEN 5 AND 64),
    -- The catalog this went to, and its id there.
    registry    text NOT NULL,
    remote_id   text NOT NULL CHECK (char_length(remote_id) BETWEEN 1 AND 100),
    status      text NOT NULL CHECK (status IN ('pending', 'accepted', 'refused')),
    -- Why the catalog's reviewers refused it.
    reason      text CHECK (char_length(reason) <= 1000),
    created_at  timestamptz NOT NULL DEFAULT now(),
    checked_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX app_publications_owner ON app_publications (tenant_id, user_id, created_at DESC);

ALTER TABLE app_publications ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_publications_own ON app_publications FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON app_publications TO bragnan_app;
