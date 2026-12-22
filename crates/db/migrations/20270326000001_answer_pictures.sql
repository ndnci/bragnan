-- Pictures of web pages shown in an answer (ADR-0122): fetched once by the server, encoded again and
-- kept with the request, so that the device of the person never calls the site. They go with it.
CREATE TABLE answer_pictures (
    run_id        uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    -- SHA-256 of the address.
    address       bytea NOT NULL CHECK (octet_length(address) = 32),
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- Without bytes: it could not be fetched, and is not asked for again before a while.
    content_type  text CHECK (content_type IN ('image/png', 'image/jpeg')),
    bytes         bytea CHECK (octet_length(bytes) BETWEEN 1 AND 2097152),
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, address),
    CHECK ((content_type IS NULL) = (bytes IS NULL))
);

ALTER TABLE answer_pictures ENABLE ROW LEVEL SECURITY;
CREATE POLICY answer_pictures_owner ON answer_pictures FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE, DELETE ON answer_pictures TO bragnan_app;
