-- The instance's own domains, next to the main one (the host of BRAGNAN_PUBLIC_URL; ADR-0075).
-- Each one is proved through DNS before anything serves it: a TXT record `_bragnan.<domain>` with
-- the token, and an address (A/AAAA) or alias (CNAME) that reaches this server. A verified domain
-- redirects to the main one and can carry people's email addresses (ADR-0074).
-- Instance administrators only. Caddy's question ("may I get a certificate for this name?") and
-- the worker's daily check read it through the system pool.
CREATE TABLE instance_domains (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- Lower-case ASCII (internationalized names in punycode), no final dot, no wildcard, no address.
    domain        text NOT NULL UNIQUE
                  CHECK (char_length(domain) BETWEEN 4 AND 253
                         AND domain ~ '^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
                         AND domain !~ '\.[0-9]+$'),
    -- Published by the administrator at `_bragnan.<domain>`; it proves nothing once known, so it is
    -- not a secret, only unguessable.
    token         text NOT NULL CHECK (token ~ '^[0-9a-f]{32}$'),
    status        text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'verified', 'failing')),
    checked_at    timestamptz,
    verified_at   timestamptz,
    -- A stable code (missing, wrong_value, lookup_failed, main_unresolved); NULL after a good check.
    last_error    text CHECK (char_length(last_error) <= 40),
    -- The domain of people's own addresses (one at most).
    use_for_mail  boolean NOT NULL DEFAULT false,
    -- The hosting platform (Coolify, Dokploy) was told to serve it.
    on_platform   boolean NOT NULL DEFAULT false,
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (NOT use_for_mail OR status <> 'pending'),
    CHECK ((status = 'pending') OR verified_at IS NOT NULL)
);
CREATE UNIQUE INDEX instance_domains_one_for_mail ON instance_domains ((true)) WHERE use_for_mail;

ALTER TABLE instance_domains ENABLE ROW LEVEL SECURITY;
CREATE POLICY instance_domains_admin ON instance_domains FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE, DELETE ON instance_domains TO bragnan_app;
