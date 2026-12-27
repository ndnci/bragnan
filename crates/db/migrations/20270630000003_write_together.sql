-- Writing in the same file at the same time (ADR-0219).

-- What is being written in a file and is not saved yet, shared by those who have it open. The server keeps what the editors send
-- each other without reading it. One room for a file at most.
CREATE TABLE file_rooms (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    file_id     uuid NOT NULL UNIQUE REFERENCES files(id) ON DELETE CASCADE,
    -- The version of the file it was written from, or last saved as.
    version     integer NOT NULL,
    -- The last change, and the last one that is in that version.
    seq         bigint NOT NULL DEFAULT 1,
    saved_seq   bigint NOT NULL DEFAULT 1,
    touched_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (saved_seq <= seq)
);
CREATE INDEX file_rooms_touched_idx ON file_rooms (touched_at);

CREATE TABLE file_room_changes (
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    room_id    uuid NOT NULL REFERENCES file_rooms(id) ON DELETE CASCADE,
    seq        bigint NOT NULL,
    data       bytea NOT NULL CHECK (octet_length(data) BETWEEN 1 AND 1048576),
    PRIMARY KEY (room_id, seq)
);

ALTER TABLE file_rooms ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_room_changes ENABLE ROW LEVEL SECURITY;

-- For those who may change the file, and nobody else: whoever only reads it sees what was saved.
CREATE POLICY file_rooms_write ON file_rooms FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));
CREATE POLICY file_room_changes_write ON file_room_changes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM file_rooms r WHERE r.id = room_id))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM file_rooms r WHERE r.id = room_id));

GRANT SELECT, INSERT, UPDATE, DELETE ON file_rooms TO bragnan_app;
GRANT SELECT, INSERT, DELETE ON file_room_changes TO bragnan_app;
