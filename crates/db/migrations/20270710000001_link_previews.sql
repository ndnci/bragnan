-- What a link of an answer leads to (ADR-0235): read once by the server and kept with the request, so that the
-- device of the person never calls the site. It goes with the request.
CREATE TABLE link_previews (
    run_id      uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    -- SHA-256 of the address.
    address     bytea NOT NULL CHECK (octet_length(address) = 32),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    title       text CHECK (char_length(title) BETWEEN 1 AND 300),
    about       text CHECK (char_length(about) BETWEEN 1 AND 500),
    -- The name the site gives itself.
    site        text CHECK (char_length(site) BETWEEN 1 AND 100),
    -- Addresses of its picture and of its icon: `answer_pictures` fetches them.
    picture     text CHECK (char_length(picture) <= 2000),
    icon        text CHECK (char_length(icon) <= 2000),
    -- False: the page could not be read, and is not asked for again before a while.
    was_read    boolean NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, address)
);

ALTER TABLE link_previews ENABLE ROW LEVEL SECURITY;
CREATE POLICY link_previews_owner ON link_previews FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE, DELETE ON link_previews TO bragnan_app;
