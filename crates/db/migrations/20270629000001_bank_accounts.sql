-- Bank accounts (ADR-0216): what people's banks say of their accounts, read only, for them alone.

-- The key a person made at Enable Banking: it reads the accounts they linked to it there.
CREATE TABLE bank_keys (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    application_id text NOT NULL CHECK (char_length(application_id) BETWEEN 1 AND 100),
    countries      text[] NOT NULL DEFAULT '{}',
    -- The private key, envelope-encrypted (purpose bank.key).
    key_version    integer NOT NULL,
    wrapped_dek    bytea NOT NULL,
    ciphertext     bytea NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id)
);

CREATE TABLE bank_sources (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind          text NOT NULL CHECK (kind IN ('simplefin', 'enable', 'file')),
    label         text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    -- Enable Banking: the bank, by its name there, its country, and the permission the person gave.
    bank          text CHECK (char_length(bank) <= 200),
    country       text CHECK (char_length(country) = 2),
    session_id    text CHECK (char_length(session_id) <= 200),
    valid_until   timestamptz,
    -- What the person comes back from their bank with, as a hash; nothing is read while it is the only thing there.
    state_hash    bytea,
    state_until   timestamptz,
    -- SimpleFIN: the address to read from, which holds its password, envelope-encrypted (purpose bank.access).
    key_version   integer,
    wrapped_dek   bytea,
    ciphertext    bytea,
    -- ok, waiting (the person is at their bank), or the last problem as a code.
    status        text NOT NULL DEFAULT 'ok' CHECK (char_length(status) <= 40),
    synced_at     timestamptz,
    -- 'infinity': a file, or a service that failed too many times (ADR-0127).
    next_sync_at  timestamptz NOT NULL DEFAULT now(),
    failures      integer NOT NULL DEFAULT 0,
    syncing_until timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT bank_sources_secret_check CHECK (
        (ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL))
);
CREATE INDEX bank_sources_user_idx ON bank_sources (tenant_id, user_id);
CREATE INDEX bank_sources_due_idx ON bank_sources (next_sync_at) WHERE kind <> 'file';

CREATE TABLE bank_accounts (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_id  uuid NOT NULL REFERENCES bank_sources(id) ON DELETE CASCADE,
    remote_id  text NOT NULL CHECK (char_length(remote_id) BETWEEN 1 AND 300),
    -- What the service calls it for as long as the permission lasts.
    handle     text CHECK (char_length(handle) <= 300),
    bank       text CHECK (char_length(bank) <= 120),
    name       text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    -- The last characters of its number: the number is not kept.
    ending     text CHECK (char_length(ending) <= 8),
    currency   text NOT NULL CHECK (char_length(currency) = 3),
    balance    numeric(24, 6),
    balance_on date,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (source_id, remote_id)
);
CREATE INDEX bank_accounts_user_idx ON bank_accounts (tenant_id, user_id);

CREATE TABLE bank_lines (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    account_id uuid NOT NULL REFERENCES bank_accounts(id) ON DELETE CASCADE,
    remote_id  text NOT NULL CHECK (char_length(remote_id) BETWEEN 1 AND 300),
    day        date NOT NULL,
    -- Less than zero: money that went out.
    amount     numeric(24, 6) NOT NULL,
    pending    boolean NOT NULL DEFAULT false,
    who        text CHECK (char_length(who) <= 200),
    what       text CHECK (char_length(what) <= 500),
    -- What a search looks at, without capitals nor accents (20270612000001_contacts.sql).
    words      text NOT NULL GENERATED ALWAYS AS (contacts_plain(coalesce(who, '') || ' ' || coalesce(what, ''))) STORED,
    UNIQUE (account_id, remote_id)
);
CREATE INDEX bank_lines_day_idx ON bank_lines (tenant_id, user_id, day DESC);

ALTER TABLE bank_keys ENABLE ROW LEVEL SECURITY;
CREATE POLICY bank_keys_own ON bank_keys FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE bank_sources ENABLE ROW LEVEL SECURITY;
CREATE POLICY bank_sources_own ON bank_sources FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE bank_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY bank_accounts_own ON bank_accounts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
ALTER TABLE bank_lines ENABLE ROW LEVEL SECURITY;
CREATE POLICY bank_lines_own ON bank_lines FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON bank_keys, bank_sources, bank_accounts, bank_lines TO bragnan_app;
