-- Files attached to a message from the composer.
--
-- An attachment is a link to a file the sender can read when they send the message; the file
-- itself lives in Files (uploaded there first). Removing the file removes the link.

CREATE TABLE message_attachments (
    message_id  uuid NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    file_id     uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    position    smallint NOT NULL CHECK (position BETWEEN 0 AND 9),
    PRIMARY KEY (message_id, file_id)
);
CREATE INDEX message_attachments_file_idx ON message_attachments (file_id);

ALTER TABLE message_attachments ENABLE ROW LEVEL SECURITY;

-- Only the sender sees their message's attachments (messages are private to their user), and
-- only files they can read can be attached.
CREATE POLICY message_attachments_owner ON message_attachments FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM messages m WHERE m.id = message_id))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM messages m WHERE m.id = message_id)
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND f.deleted_at IS NULL));

GRANT SELECT, INSERT, DELETE ON message_attachments TO bragnan_app;
