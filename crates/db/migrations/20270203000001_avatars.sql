-- Avatars of people and icons of workspaces (ADR-0067).
--
-- A person shows their own picture, one of the drawn avatars shipped with the web app, or their
-- initials. A workspace shows its own picture, a symbol from a short list, or its first letter;
-- the symbol and the letter take a colour from a small palette. Pictures are small (re-encoded,
-- at most 256 × 256) and live here, next to what they belong to: row security decides who reads
-- them, backups carry them, and moving files to another storage location never leaves them behind.

ALTER TABLE users ADD COLUMN avatar_drawn text CHECK (avatar_drawn ~ '^[fm][1-5]$');
-- Column grants add up: the person may now change this column of their own row too.
GRANT UPDATE (avatar_drawn) ON users TO bragnan_app;

ALTER TABLE workspaces
    ADD COLUMN icon text CHECK (icon ~ '^[a-z][a-z0-9-]{0,39}$'),
    ADD COLUMN icon_color text CHECK (icon_color ~ '^[a-z]{3,12}$');
GRANT UPDATE (icon, icon_color) ON workspaces TO bragnan_app;

CREATE TABLE user_pictures (
    user_id       uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    content_type  text NOT NULL CHECK (content_type IN ('image/png', 'image/jpeg')),
    bytes         bytea NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 524288),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE workspace_pictures (
    workspace_id  uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL,
    content_type  text NOT NULL CHECK (content_type IN ('image/png', 'image/jpeg')),
    bytes         bytea NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 524288),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);

ALTER TABLE user_pictures ENABLE ROW LEVEL SECURITY;
ALTER TABLE workspace_pictures ENABLE ROW LEVEL SECURITY;

-- A picture of a person is seen by whoever sees the person (themself and the members of the
-- workspaces they share); only the person changes it.
CREATE POLICY user_pictures_read ON user_pictures FOR SELECT TO bragnan_app USING (
    tenant_id = app_tenant() AND (
        user_id = app_user()
        OR user_id IN (SELECT m.user_id FROM memberships m WHERE m.workspace_id = ANY (app_workspaces()))
    )
);
CREATE POLICY user_pictures_own ON user_pictures FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

-- A workspace's picture is seen by its members; only its owners and administrators change it.
CREATE POLICY workspace_pictures_read ON workspace_pictures FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY workspace_pictures_admin ON workspace_pictures FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
    WITH CHECK (tenant_id = app_tenant() AND app_workspace_role(workspace_id) IN ('owner', 'admin'));

GRANT SELECT, INSERT, UPDATE, DELETE ON user_pictures, workspace_pictures TO bragnan_app;
