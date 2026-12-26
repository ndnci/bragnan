-- Folders of a person's drives that are kept in their memory (ADR-0190): what they hold is read, then read again when
-- it changes. The documents themselves are ordinary `sources`.

CREATE TABLE memory_folders (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Without its drive, a folder is no longer followed. What was read stays, as any other document.
    drive_id    uuid NOT NULL REFERENCES drives(id) ON DELETE CASCADE,
    -- As the drive names it; '' is its root.
    folder      text NOT NULL CHECK (char_length(folder) <= 2000),
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 300),
    context_id  uuid REFERENCES contexts(id) ON DELETE SET NULL,
    -- Documents that wait to be read, the last time the folder was looked at.
    waiting     integer NOT NULL DEFAULT 0,
    -- It holds more than is kept.
    truncated   boolean NOT NULL DEFAULT false,
    next_at     timestamptz NOT NULL DEFAULT now(),
    -- The last time all of it was looked at.
    seen_at     timestamptz,
    -- Why it was not, the last time: a code.
    error       text CHECK (char_length(error) <= 40),
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, drive_id, folder)
);
CREATE INDEX memory_folders_due_idx ON memory_folders (next_at);

CREATE TABLE memory_folder_files (
    folder_id   uuid NOT NULL REFERENCES memory_folders(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    item        text NOT NULL CHECK (char_length(item) <= 2000),
    name        text NOT NULL,
    -- What tells that it changed: its size and its date.
    stamp       text NOT NULL,
    bytes       bigint NOT NULL DEFAULT 0,
    -- What it became. Null when it could not be read (`skipped` says why), or when the person made Bragnan forget it.
    source_id   uuid REFERENCES sources(id) ON DELETE SET NULL,
    -- It came into the memory from here, not from an upload of the same content: it goes with the folder.
    ours        boolean NOT NULL DEFAULT true,
    skipped     text CHECK (char_length(skipped) <= 40),
    -- Since when it is no longer in the folder.
    gone_at     timestamptz,
    PRIMARY KEY (folder_id, item)
);
CREATE INDEX memory_folder_files_source_idx ON memory_folder_files (source_id);

ALTER TABLE memory_folders ENABLE ROW LEVEL SECURITY;
CREATE POLICY memory_folders_own ON memory_folders FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE memory_folder_files ENABLE ROW LEVEL SECURITY;
CREATE POLICY memory_folder_files_own ON memory_folder_files FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON memory_folders, memory_folder_files TO bragnan_app;
