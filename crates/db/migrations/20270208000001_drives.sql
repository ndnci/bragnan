-- Personal drives (S-006, ADR-0072): Google Drive, OneDrive, Dropbox, WebDAV (Nextcloud…) and a
-- person's own S3 bucket, read and changed on demand. Bragnan's own files stay the main storage.
--
-- A drive belongs to one person and is invisible to everyone else and to their agents. An
-- instance administrator may share one of their own drives with workspaces they belong to;
-- members of those workspaces then read it (and change it when the share allows writing).

-- Sign-ins for drives: Dropbox joins Google and Microsoft, and connections get a `drive` purpose.
-- The fixed lists become patterns, checked by the code (Provider::parse, Purpose::parse), so that
-- migrations adding providers or purposes never undo one another.
ALTER TABLE oauth_connections DROP CONSTRAINT IF EXISTS oauth_connections_provider_check;
ALTER TABLE oauth_connections DROP CONSTRAINT IF EXISTS oauth_connections_purpose_check;
ALTER TABLE oauth_connections
    ADD CONSTRAINT oauth_connections_provider_check CHECK (provider ~ '^[a-z][a-z_]{1,29}$'),
    ADD CONSTRAINT oauth_connections_purpose_check CHECK (purpose ~ '^[a-z][a-z_]{1,29}$');
ALTER TABLE oauth_attempts DROP CONSTRAINT IF EXISTS oauth_attempts_provider_check;
ALTER TABLE oauth_attempts DROP CONSTRAINT IF EXISTS oauth_attempts_purpose_check;
ALTER TABLE oauth_attempts
    ADD CONSTRAINT oauth_attempts_provider_check CHECK (provider ~ '^[a-z][a-z_]{1,29}$'),
    ADD CONSTRAINT oauth_attempts_purpose_check CHECK (purpose ~ '^[a-z][a-z_]{1,29}$');

CREATE TABLE drives (
    id                  uuid PRIMARY KEY,
    tenant_id           uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- The owner: the only person who sees it unless it is shared.
    user_id             uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind                text NOT NULL CHECK (kind IN ('google_drive', 'onedrive', 'dropbox', 'webdav', 's3')),
    label               text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    -- Not secret. webdav: {url, username}; s3: {endpoint, region, bucket, prefix, path_style};
    -- signed-in drives: {account}.
    config              jsonb NOT NULL DEFAULT '{}',
    -- A private-network address (a Nextcloud or MinIO at home): instance administrators only.
    allow_private       boolean NOT NULL DEFAULT false,
    -- webdav: {password}; s3: {access_key, secret_key}; envelope-encrypted (purpose drive.credentials).
    key_version         integer,
    wrapped_dek         bytea,
    ciphertext          bytea,
    -- The last characters of the user name or access key, to recognise it.
    key_hint            text CHECK (char_length(key_hint) <= 8),
    -- Google Drive, OneDrive and Dropbox: the sign-in that holds the tokens.
    oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE SET NULL,
    -- active, needs_sign_in (the service no longer accepts it), unreachable, refused.
    status              text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'needs_sign_in', 'unreachable', 'refused')),
    last_error          text CHECK (char_length(last_error) <= 200),
    checked_at          timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT drives_secret_check CHECK (
        (ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL)
        AND (kind NOT IN ('webdav', 's3') OR ciphertext IS NOT NULL))
);
CREATE INDEX drives_user_idx ON drives (user_id);
CREATE INDEX drives_oauth_idx ON drives (oauth_connection_id);

-- A drive an instance administrator shares with a workspace.
CREATE TABLE drive_shares (
    drive_id     uuid NOT NULL REFERENCES drives(id) ON DELETE CASCADE,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- The drive's owner (who shared it).
    owner_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Members may upload, rename and delete there too.
    can_write    boolean NOT NULL DEFAULT false,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (drive_id, workspace_id)
);
CREATE INDEX drive_shares_workspace_idx ON drive_shares (workspace_id);

-- What the caller may do with a drive: owner, write, read, or NULL (nothing; also for a drive of
-- another tenant). Reads the shares without their row-level security, for the drives policy.
CREATE FUNCTION app_drive_access(p_drive uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT CASE
        WHEN d.user_id = app_user() THEN 'owner'
        WHEN bool_or(s.can_write) THEN 'write'
        WHEN count(s.drive_id) > 0 THEN 'read'
    END
    FROM drives d
    LEFT JOIN drive_shares s ON s.drive_id = d.id AND s.workspace_id = ANY (app_workspaces())
    WHERE d.id = p_drive AND d.tenant_id = app_tenant()
    GROUP BY d.user_id
$$;
REVOKE ALL ON FUNCTION app_drive_access(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_drive_access(uuid) TO bragnan_app;

ALTER TABLE drives ENABLE ROW LEVEL SECURITY;
-- The owner reads and changes their drives; members of a workspace it is shared with read it.
CREATE POLICY drives_read ON drives FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_drive_access(id) IS NOT NULL));
CREATE POLICY drives_insert ON drives FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY drives_update ON drives FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY drives_delete ON drives FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON drives TO bragnan_app;

ALTER TABLE drive_shares ENABLE ROW LEVEL SECURITY;
-- The owner and the members of the workspace see a share.
CREATE POLICY drive_shares_read ON drive_shares FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (owner_id = app_user() OR workspace_id = ANY (app_workspaces())));
-- Only an instance administrator shares, only their own drive, only with a shared workspace they
-- belong to.
CREATE POLICY drive_shares_write ON drive_shares FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND owner_id = app_user() AND app_is_instance_admin()
        AND EXISTS (SELECT 1 FROM drives d WHERE d.id = drive_id AND d.user_id = app_user())
        AND workspace_id = ANY (app_workspaces())
        AND EXISTS (SELECT 1 FROM workspaces w WHERE w.id = workspace_id AND w.kind <> 'personal'));
CREATE POLICY drive_shares_update ON drive_shares FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_id = app_user() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND owner_id = app_user() AND app_is_instance_admin());
-- The owner may always stop sharing (also after losing the administrator role).
CREATE POLICY drive_shares_delete ON drive_shares FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON drive_shares TO bragnan_app;
