-- Ways out to the internet (ADR-0137): a proxy or a VPN the traffic goes through, so that a site sees
-- another address than the server's. One of the instance is for everyone (user_id is null); one of a
-- member is for their own requests only and nobody else sees it, administrators included.
CREATE TABLE ways_out (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid REFERENCES users(id) ON DELETE CASCADE,
    label        text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    -- What the person chose in the list (`tailscale`, `freebox`, `proton`…, `own`): its name and its guide.
    service      text NOT NULL CHECK (service ~ '^[a-z][a-z0-9_]{1,39}$'),
    kind         text NOT NULL CHECK (kind IN ('http', 'socks5', 'wireguard', 'tailscale')),
    -- Not secret. http, socks5: {host, port, username}; wireguard: {endpoint}; tailscale: {exit_node, server}.
    config       jsonb NOT NULL DEFAULT '{}',
    -- The password, the WireGuard file or the key of Tailscale; envelope-encrypted (purpose way_out.secret).
    key_version  integer,
    wrapped_dek  bytea,
    ciphertext   bytea,
    -- What goes through it: pages, browser, apis, code.
    uses         text[] NOT NULL DEFAULT '{pages,browser}'
                 CHECK (uses <@ ARRAY['pages', 'browser', 'apis', 'code']),
    -- always; sites: only those listed; refused: once more by it when a site refuses the server's address.
    rule         text NOT NULL DEFAULT 'refused' CHECK (rule IN ('always', 'sites', 'refused')),
    sites        text[] NOT NULL DEFAULT '{}' CHECK (cardinality(sites) <= 100),
    enabled      boolean NOT NULL DEFAULT true,
    -- The last check: `ok`, or why nothing came through (bragnan_net::way_out::Failure), or `same_address`: it
    -- answers, but sites still see the server's own address.
    status       text NOT NULL DEFAULT 'unchecked' CHECK (status ~ '^[a-z_]{2,20}$'),
    seen_address text CHECK (char_length(seen_address) <= 64),
    seen_country text CHECK (seen_country ~ '^[A-Z]{2}$'),
    checked_at   timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT ways_out_secret_check CHECK (
        (ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL)
        AND (kind NOT IN ('wireguard', 'tailscale') OR ciphertext IS NOT NULL)),
    CONSTRAINT ways_out_sites_check CHECK (rule <> 'sites' OR cardinality(sites) > 0)
);
CREATE INDEX ways_out_user_idx ON ways_out (tenant_id, user_id);

ALTER TABLE ways_out ENABLE ROW LEVEL SECURITY;
-- Everyone sees those of the instance (their requests go through them), and their own.
CREATE POLICY ways_out_read ON ways_out FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR user_id IS NULL));
CREATE POLICY ways_out_insert ON ways_out FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('server'))));
CREATE POLICY ways_out_update ON ways_out FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('server'))))
    WITH CHECK (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('server'))));
CREATE POLICY ways_out_delete ON ways_out FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR (user_id IS NULL AND app_can('server'))));
GRANT SELECT, INSERT, UPDATE, DELETE ON ways_out TO bragnan_app;

-- The way out a request's browser goes by, by its name: what the assistant says when a site refuses it too.
ALTER TABLE browser_sessions ADD COLUMN way_out text CHECK (char_length(way_out) <= 80);
