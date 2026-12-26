-- Contacts (ADR-0192): the address books a person already has, read so that Bragnan finds an address or a number.

-- Without capitals nor accents, so that "zoe" finds "Zoé".
CREATE FUNCTION contacts_plain(s text) RETURNS text LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT regexp_replace(normalize(lower(s), NFD), U&'[\0300-\036F]', '', 'g')
$$;

CREATE TABLE contact_accounts (
    id                  uuid PRIMARY KEY,
    tenant_id           uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id             uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind                text NOT NULL CHECK (kind IN ('google', 'microsoft', 'carddav', 'file')),
    label               text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    -- CardDAV: the address the person gave, and their user name.
    url                 text CHECK (char_length(url) <= 2000),
    username            text CHECK (char_length(username) <= 254),
    -- The password, envelope-encrypted (purpose contacts.secret).
    key_version         integer,
    wrapped_dek         bytea,
    ciphertext          bytea,
    oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE SET NULL,
    -- ok, or the last problem as a code.
    status              text NOT NULL DEFAULT 'ok' CHECK (char_length(status) <= 40),
    synced_at           timestamptz,
    -- 'infinity': a file, or a service that failed too many times (ADR-0127).
    next_sync_at        timestamptz NOT NULL DEFAULT now(),
    failures            integer NOT NULL DEFAULT 0,
    syncing_until       timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT contact_accounts_secret_check CHECK (
        (ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL))
);
CREATE INDEX contact_accounts_user_idx ON contact_accounts (tenant_id, user_id);
CREATE INDEX contact_accounts_due_idx ON contact_accounts (next_sync_at) WHERE kind <> 'file';

CREATE TABLE contacts (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    account_id   uuid NOT NULL REFERENCES contact_accounts(id) ON DELETE CASCADE,
    remote_id    text NOT NULL CHECK (char_length(remote_id) BETWEEN 1 AND 2000),
    etag         text,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    first_name   text CHECK (char_length(first_name) <= 100),
    last_name    text CHECK (char_length(last_name) <= 100),
    nickname     text CHECK (char_length(nickname) <= 100),
    organization text CHECK (char_length(organization) <= 200),
    job          text CHECK (char_length(job) <= 200),
    -- [{value, label}]
    emails       jsonb NOT NULL DEFAULT '[]'::jsonb,
    phones       jsonb NOT NULL DEFAULT '[]'::jsonb,
    birth_day    smallint CHECK (birth_day BETWEEN 1 AND 31),
    birth_month  smallint CHECK (birth_month BETWEEN 1 AND 12),
    birth_year   smallint CHECK (birth_year BETWEEN 1880 AND 2200),
    address      text CHECK (char_length(address) <= 500),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    -- What a search looks at.
    words        text NOT NULL GENERATED ALWAYS AS (
        contacts_plain(name || ' ' || coalesce(nickname, '') || ' ' || coalesce(organization, '') || ' ' || coalesce(job, '')
            || ' ' || jsonb_path_query_array(emails, '$[*].value')::text)
    ) STORED,
    UNIQUE (account_id, remote_id),
    CHECK ((birth_day IS NULL) = (birth_month IS NULL))
);
CREATE INDEX contacts_user_idx ON contacts (tenant_id, user_id);

ALTER TABLE contact_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY contact_accounts_own ON contact_accounts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE contacts ENABLE ROW LEVEL SECURITY;
CREATE POLICY contacts_own ON contacts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON contact_accounts, contacts TO bragnan_app;
