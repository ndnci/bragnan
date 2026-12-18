-- Spending limits per card (ADR-0054): what the assistant may pay with one card, per payment, per
-- day, week or month (in the card owner's time zone) and in all, in any combination. A payment
-- over one of them is refused, never asked, whoever uses the card. Written on screen by the
-- card's owner, never by a tool. Amounts are in hundredths of the currency unit.
CREATE TABLE card_limits (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    card_id     uuid NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
    period      text NOT NULL CHECK (period IN ('payment', 'day', 'week', 'month', 'total')),
    amount      bigint NOT NULL CHECK (amount > 0 AND amount <= 100000000000),
    currency    text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (card_id, period)
);
CREATE INDEX card_limits_user_idx ON card_limits (user_id);

ALTER TABLE card_limits ENABLE ROW LEVEL SECURITY;
CREATE POLICY card_limits_own ON card_limits FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
-- Someone a card is shared with is bound by its limits, so they read them (never change them).
CREATE POLICY card_limits_shared_read ON card_limits FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND card_id = ANY (app_shared_secrets()));
GRANT SELECT, INSERT, UPDATE, DELETE ON card_limits TO bragnan_app;

-- The card a payment was made with, when the assistant filled it from the vault.
ALTER TABLE purchase_attempts ADD COLUMN card_id uuid REFERENCES secrets(id) ON DELETE SET NULL;
CREATE INDEX purchase_attempts_card_idx ON purchase_attempts (card_id, created_at) WHERE card_id IS NOT NULL;

-- What a card has paid or reserved in a currency, by everyone who uses it, since the start of the
-- current `p_unit` (day, week, month; NULL for all time) in its owner's time zone, leaving out the
-- call `p_except`. Only a sum, and only for a card the caller may see (theirs or shared with
-- them): nobody reads another person's purchases through it.
CREATE FUNCTION card_spent(p_card uuid, p_currency text, p_unit text, p_except text) RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT COALESCE(sum(a.amount), 0)::bigint
    FROM secrets s
    JOIN users u ON u.id = s.owner_user_id
    JOIN purchase_attempts a ON a.card_id = s.id AND a.tenant_id = s.tenant_id
    WHERE s.id = p_card AND s.tenant_id = app_tenant()
      AND (s.owner_user_id = app_user() OR s.id = ANY (app_shared_secrets()))
      AND a.currency = p_currency
      AND a.status IN ('approved', 'submitted', 'bank_confirmation')
      AND (p_unit IS NULL
           OR a.created_at >= date_trunc(p_unit, now() AT TIME ZONE u.timezone) AT TIME ZONE u.timezone)
      AND (p_except IS NULL OR a.call_key <> p_except)
$$;
REVOKE ALL ON FUNCTION card_spent(uuid, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION card_spent(uuid, text, text, text) TO bragnan_app;
