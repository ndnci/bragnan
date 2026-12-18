-- Addresses on the instance's own domain (ADR-0074). Relaynest keeps the domain, the addresses and
-- the mail; Bragnan keeps which address belongs to whom, so that nobody reaches another person's
-- addresses or messages.

-- The domain an administrator set up, as Relaynest knows it. System-wide: one per instance.
ALTER TABLE instance_settings
    ADD COLUMN relaynest_provider_id uuid,
    ADD COLUMN relaynest_domain_id   uuid,
    ADD COLUMN relaynest_domain      text CHECK (length(relaynest_domain) BETWEEN 3 AND 253);

CREATE FUNCTION set_relaynest_domain(p_provider uuid, p_domain_id uuid, p_domain text)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can set up the mail domain' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET relaynest_provider_id = p_provider, relaynest_domain_id = p_domain_id,
           relaynest_domain = p_domain, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_relaynest_domain(uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_relaynest_domain(uuid, uuid, text) TO bragnan_app;

-- A person's addresses: their main address (one, which sends), aliases, and temporary addresses
-- that stop receiving at expires_at. Relaynest's identifiers only, never a message.
CREATE TABLE own_addresses (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind          text NOT NULL CHECK (kind IN ('main', 'alias', 'temporary')),
    address       text NOT NULL UNIQUE
                  CHECK (length(address) BETWEEN 3 AND 254 AND address = lower(address)),
    -- The identity (main address) or the alias, in Relaynest.
    relaynest_id  uuid NOT NULL,
    -- The person's mailbox and main identity in Relaynest, the same on each of their rows.
    mailbox_id    uuid NOT NULL,
    identity_id   uuid NOT NULL,
    note          text CHECK (length(note) <= 80),
    expires_at    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'temporary') = (expires_at IS NOT NULL))
);
CREATE UNIQUE INDEX own_addresses_one_main_idx ON own_addresses (user_id) WHERE kind = 'main';
CREATE INDEX own_addresses_user_idx ON own_addresses (user_id, created_at);

ALTER TABLE own_addresses ENABLE ROW LEVEL SECURITY;
CREATE POLICY own_addresses_own ON own_addresses FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON own_addresses TO bragnan_app;
