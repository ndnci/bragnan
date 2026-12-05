-- Auto-organize (S-005): opt-in rules that sort new files into folders.
--
-- A workspace has no rule until someone writes one. A rule matches on the name, the extension, the
-- detected type and where the file came from, and either suggests a folder (and tags) or moves the
-- file there at once. Every suggestion and move is kept as an action so it can be accepted,
-- dismissed or undone. A file whose content already sits in the target folder is never moved
-- automatically: it becomes a suggestion that names the duplicate.

CREATE TYPE file_rule_mode AS ENUM ('suggest', 'move');

CREATE TABLE file_rules (
    id                uuid PRIMARY KEY,
    tenant_id         uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id      uuid NOT NULL,
    name              text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    enabled           boolean NOT NULL DEFAULT true,
    mode              file_rule_mode NOT NULL DEFAULT 'suggest',
    -- Lower runs first; the first matching rule wins.
    position          integer NOT NULL DEFAULT 0,
    -- Conditions (all given ones must hold; at least one is required).
    name_contains     text CHECK (name_contains IS NULL OR char_length(name_contains) BETWEEN 1 AND 100),
    extensions        text[] NOT NULL DEFAULT '{}' CHECK (cardinality(extensions) <= 20),
    mime_prefix       text CHECK (mime_prefix IS NULL OR char_length(mime_prefix) BETWEEN 1 AND 80),
    source            text CHECK (source IS NULL OR source IN ('upload', 'agent', 'automation', 'connector', 'import')),
    -- What it does.
    target_folder_id  uuid NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    add_tags          text[] NOT NULL DEFAULT '{}' CHECK (cardinality(add_tags) <= 10),
    created_by        uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CHECK (name_contains IS NOT NULL OR cardinality(extensions) > 0 OR mime_prefix IS NOT NULL OR source IS NOT NULL),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX file_rules_workspace_idx ON file_rules (workspace_id, position);

CREATE TYPE file_organize_status AS ENUM ('suggested', 'applied', 'dismissed', 'undone');

CREATE TABLE file_organize_actions (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id    uuid NOT NULL,
    file_id         uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    rule_id         uuid REFERENCES file_rules(id) ON DELETE SET NULL,
    -- Kept apart from the rule so the history reads the same after the rule changes.
    rule_name       text NOT NULL,
    status          file_organize_status NOT NULL,
    from_folder_id  uuid REFERENCES folders(id) ON DELETE SET NULL,
    to_folder_id    uuid NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    old_name        text NOT NULL,
    -- Set when the move had to number the name to avoid a clash.
    new_name        text,
    -- The tags the move added (only those the file did not have).
    added_tags      text[] NOT NULL DEFAULT '{}',
    -- A file in the target folder with the same content.
    duplicate_of    uuid REFERENCES files(id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    decided_at      timestamptz,
    decided_by      uuid REFERENCES users(id) ON DELETE SET NULL,
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
-- At most one open suggestion per file.
CREATE UNIQUE INDEX file_organize_open_idx ON file_organize_actions (file_id) WHERE status = 'suggested';
CREATE INDEX file_organize_workspace_idx ON file_organize_actions (workspace_id, created_at DESC);

ALTER TABLE file_rules ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_organize_actions ENABLE ROW LEVEL SECURITY;

-- Members read; owners, admins and members write (viewers only read), like the files themselves.
CREATE POLICY file_rules_read ON file_rules FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY file_rules_write ON file_rules FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY file_organize_read ON file_organize_actions FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY file_organize_write ON file_organize_actions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id)
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND f.workspace_id = file_organize_actions.workspace_id));

GRANT SELECT, INSERT, UPDATE, DELETE ON file_rules TO bragnan_app;
GRANT SELECT, INSERT, UPDATE ON file_organize_actions TO bragnan_app;
