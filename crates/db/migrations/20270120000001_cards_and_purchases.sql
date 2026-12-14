-- Payment cards and purchase rules (ADR-0054).

-- A card is a vault item like the others: encrypted fields, its brand and last digits in clear.
ALTER TABLE secrets DROP CONSTRAINT secrets_kind_check;
ALTER TABLE secrets ADD CONSTRAINT secrets_kind_check
    CHECK (kind IN ('login', 'api_key', 'note', 'totp', 'provider_key', 'connector_token', 'card'));

-- The person's standing approvals for purchases, written on screen and never by a tool. Amounts
-- are in hundredths of the currency unit.
CREATE TABLE purchase_rules (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    merchant     text NOT NULL CHECK (merchant ~ '^[a-z0-9]([a-z0-9.-]{0,251}[a-z0-9])?$'),
    product      text CHECK (product IS NULL OR char_length(product) BETWEEN 1 AND 200),
    max_amount   bigint NOT NULL CHECK (max_amount > 0 AND max_amount <= 100000000000),
    currency     text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    monthly_cap  bigint CHECK (monthly_cap IS NULL OR monthly_cap >= max_amount),
    expires_at   timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX purchase_rules_user_idx ON purchase_rules (user_id, merchant);

ALTER TABLE purchase_rules ENABLE ROW LEVEL SECURITY;
CREATE POLICY purchase_rules_own ON purchase_rules FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
-- Locked while an amount is reserved under its cap (SELECT … FOR UPDATE).
GRANT SELECT, INSERT, UPDATE, DELETE ON purchase_rules TO bragnan_app;

-- Every purchase the assistant tried: one row per tool call (its idempotency key).
CREATE TABLE purchase_attempts (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    run_id      uuid REFERENCES runs(id) ON DELETE SET NULL,
    call_key    text NOT NULL CHECK (char_length(call_key) <= 300),
    merchant    text NOT NULL CHECK (char_length(merchant) BETWEEN 1 AND 253),
    product     text NOT NULL CHECK (char_length(product) BETWEEN 1 AND 200),
    amount      bigint NOT NULL CHECK (amount > 0),
    currency    text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    -- The rule that covered it; `by_rule` stays true when that rule is removed later.
    rule_id     uuid REFERENCES purchase_rules(id) ON DELETE SET NULL,
    by_rule     boolean NOT NULL DEFAULT false,
    status      text NOT NULL CHECK (status IN ('asked', 'approved', 'submitted', 'bank_confirmation', 'failed')),
    reason      text CHECK (reason IS NULL OR char_length(reason) <= 100),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, call_key)
);
CREATE INDEX purchase_attempts_user_idx ON purchase_attempts (user_id, created_at DESC);
CREATE INDEX purchase_attempts_rule_idx ON purchase_attempts (rule_id, created_at) WHERE rule_id IS NOT NULL;

ALTER TABLE purchase_attempts ENABLE ROW LEVEL SECURITY;
CREATE POLICY purchase_attempts_own ON purchase_attempts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON purchase_attempts TO bragnan_app;
