-- Virtual cards (ADR-0079): card issuers a person connects, and the cards Bragnan makes there for
-- one purchase. Credentials and every token an issuer gives live sealed in a vault item of kind
-- connector_token; card numbers are never stored: a card's vault item holds only its id here, and
-- its number is read from the issuer when a checkout is filled.
CREATE TABLE card_issuers (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind           text NOT NULL CHECK (kind IN ('bunq', 'privacy', 'revolut_business', 'qonto', 'stripe_issuing', 'airwallex', 'lithic')),
    environment    text NOT NULL CHECK (environment IN ('live', 'sandbox')),
    label          text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 60),
    secret_id      uuid NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
    -- sign_in: waiting for the person to allow Bragnan on the issuer's site; active: checked and
    -- usable; failed: the last check failed (`error` says why).
    status         text NOT NULL CHECK (status IN ('sign_in', 'active', 'failed')),
    error          text CHECK (error IS NULL OR char_length(error) <= 300),
    account_name   text CHECK (account_name IS NULL OR char_length(account_name) <= 100),
    currencies     text[] NOT NULL DEFAULT '{}',
    is_default     boolean NOT NULL DEFAULT false,
    -- The single-use `state` of a sign-in on the issuer's site, as a SHA-256, and its end.
    sign_in_state  bytea,
    sign_in_until  timestamptz,
    checked_at     timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX card_issuers_user_idx ON card_issuers (tenant_id, user_id);
CREATE UNIQUE INDEX card_issuers_one_default ON card_issuers (user_id) WHERE is_default;
CREATE UNIQUE INDEX card_issuers_sign_in ON card_issuers (sign_in_state) WHERE sign_in_state IS NOT NULL;

ALTER TABLE card_issuers ENABLE ROW LEVEL SECURITY;
CREATE POLICY card_issuers_own ON card_issuers FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON card_issuers TO bragnan_app;

CREATE TABLE issued_cards (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- An issuer is only removed once its open cards are closed.
    issuer_id        uuid NOT NULL REFERENCES card_issuers(id) ON DELETE CASCADE,
    run_id           uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- The tool call that asked for it: one card per call, whatever the retries.
    call_key         text NOT NULL CHECK (char_length(call_key) BETWEEN 1 AND 200),
    -- The card's vault item: kind card, holding only this row's id.
    secret_id        uuid UNIQUE REFERENCES secrets(id) ON DELETE SET NULL,
    remote_id        text CHECK (remote_id IS NULL OR char_length(remote_id) BETWEEN 1 AND 100),
    last4            text CHECK (last4 IS NULL OR last4 ~ '^[0-9]{4}$'),
    merchant         text NOT NULL CHECK (char_length(merchant) BETWEEN 1 AND 253),
    amount           bigint NOT NULL CHECK (amount > 0 AND amount <= 100000000000),
    currency         text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    -- approval: waiting for the person's approval in the issuer's app; active; frozen; closed;
    -- failed: never made.
    state            text NOT NULL CHECK (state IN ('approval', 'active', 'frozen', 'closed', 'failed')),
    -- The issuer's approval session (not a credential: useless without the connection's token).
    approval_token   text CHECK (approval_token IS NULL OR char_length(approval_token) <= 200),
    error            text CHECK (error IS NULL OR char_length(error) <= 300),
    -- When Bragnan closes it at the latest, whatever happened.
    close_after      timestamptz NOT NULL,
    close_attempts   integer NOT NULL DEFAULT 0,
    next_attempt_at  timestamptz,
    closed_at        timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, call_key)
);
CREATE INDEX issued_cards_user_idx ON issued_cards (tenant_id, user_id, created_at DESC);
CREATE INDEX issued_cards_open_idx ON issued_cards (close_after) WHERE state IN ('approval', 'active', 'frozen');

ALTER TABLE issued_cards ENABLE ROW LEVEL SECURITY;
CREATE POLICY issued_cards_own ON issued_cards FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON issued_cards TO bragnan_app;

-- Ends a run's cards early: once a run is over, its cards close at the next sweep.
CREATE INDEX issued_cards_run_idx ON issued_cards (run_id) WHERE run_id IS NOT NULL;
