-- Science kits (ADR-0100): software environments installed once for the instance, read-only in
-- every workshop.

-- One row per kit an administrator installed. The sandbox controller keeps the folders; this table
-- says which one workshops use, and what is asked of the controller.
-- System table: no tenant data, not reachable by the app role.
CREATE TABLE instance_kits (
    kit          text PRIMARY KEY CHECK (kit ~ '^[a-z][a-z0-9]{0,30}$'),
    -- The version wanted: the catalog's when it was asked for.
    version      text NOT NULL CHECK (version ~ '^[0-9][0-9a-z.]{0,30}$'),
    -- The folder workshops use: none until a first installation ended.
    folder       text CHECK (folder ~ '^[a-z][a-z0-9]{0,30}-[0-9][0-9a-z.]{0,30}$'),
    -- waiting: to install (or update); installing: the controller is at it; ready: the folder is
    -- the version wanted; failed: the last installation did not end well; removing: to delete.
    state        text NOT NULL DEFAULT 'waiting'
                 CHECK (state IN ('waiting', 'installing', 'ready', 'failed', 'removing')),
    error        text CHECK (char_length(error) <= 600),
    bytes        bigint CHECK (bytes >= 0),
    -- The folder an update replaced, deleted an hour later: workshops open then still use it.
    previous     text CHECK (previous ~ '^[a-z][a-z0-9]{0,30}-[0-9][0-9a-z.]{0,30}$'),
    replaced_at  timestamptz,
    -- Who asked for it last (an account, kept even if it is deleted: no foreign key).
    asked_by     uuid,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((state = 'failed') = (error IS NOT NULL)),
    CHECK ((previous IS NULL) = (replaced_at IS NULL))
);
ALTER TABLE instance_kits ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON instance_kits FROM bragnan_app;
