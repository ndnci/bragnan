-- Statistics retention (H-004). Model usage is kept call by call for a detail window
-- (BRAGNAN_USAGE_DETAIL_DAYS); older calls are rolled up into one row per day, user, agent and
-- model, then deleted. Statistics and budgets read the daily rows before the watermark and the
-- detailed calls after it, so nothing is counted twice or lost.

CREATE TABLE usage_daily (
    tenant_id              uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    day                    date NOT NULL,
    workspace_id           uuid NOT NULL,
    user_id                uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    agent_id               uuid,
    provider_id            uuid REFERENCES model_providers(id) ON DELETE SET NULL,
    model                  text NOT NULL,
    currency               text NOT NULL,
    calls                  bigint NOT NULL,
    tokens_in              bigint NOT NULL,
    tokens_out             bigint NOT NULL,
    cached_tokens          bigint NOT NULL,
    cache_write_tokens     bigint NOT NULL,
    reasoning_tokens       bigint NOT NULL,
    -- Priced calls only; calls without a known price are counted in unpriced_calls.
    cost_micros            bigint NOT NULL,
    unpriced_calls         bigint NOT NULL,
    estimated_calls        bigint NOT NULL,
    estimated_cost_micros  bigint NOT NULL,
    savings_micros         bigint NOT NULL
);
CREATE INDEX usage_daily_tenant_day ON usage_daily (tenant_id, day);
CREATE INDEX usage_daily_user_day ON usage_daily (tenant_id, user_id, day);

ALTER TABLE usage_daily ENABLE ROW LEVEL SECURITY;
CREATE POLICY usage_daily_own ON usage_daily FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_is_instance_admin()));
GRANT SELECT ON usage_daily TO bragnan_app;

-- Instance-wide watermark: detailed calls exist from `detail_from` on; daily rows cover the days
-- before it. No tenant data.
CREATE TABLE usage_retention (
    singleton    boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    detail_from  timestamptz NOT NULL DEFAULT '-infinity'
);
INSERT INTO usage_retention DEFAULT VALUES;
GRANT SELECT ON usage_retention TO bragnan_app;

-- What a cached token saved: the input price minus the cached input price of the same price row.
CREATE FUNCTION usage_savings_micros(cached bigint, p model_prices) RETURNS bigint
LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE
        WHEN p.id IS NULL OR p.cached_input_per_mtok IS NULL THEN 0
        ELSE greatest(cached * (p.input_per_mtok - p.cached_input_per_mtok) / 1000000, 0)
    END
$$;

-- Rolls up every detailed call before `until` (a UTC day boundary) and deletes them. Days already
-- rolled up are never touched again. Returns the number of calls rolled up.
CREATE FUNCTION usage_rollup(until timestamptz) RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    since timestamptz;
    moved bigint;
BEGIN
    SELECT detail_from INTO since FROM usage_retention FOR UPDATE;
    IF until <= since THEN
        RETURN 0;
    END IF;
    INSERT INTO usage_daily
    SELECT u.tenant_id, (u.created_at AT TIME ZONE 'UTC')::date, u.workspace_id, u.user_id,
           u.agent_id, u.provider_id, u.model, u.currency,
           count(*), sum(u.tokens_in), sum(u.tokens_out), sum(u.cached_tokens),
           sum(u.cache_write_tokens), sum(u.reasoning_tokens),
           coalesce(sum(u.cost_micros), 0),
           count(*) FILTER (WHERE u.cost_micros IS NULL),
           count(*) FILTER (WHERE u.estimated),
           coalesce(sum(u.cost_micros) FILTER (WHERE u.estimated), 0),
           sum(usage_savings_micros(u.cached_tokens, p))
    FROM usage_records u
    LEFT JOIN model_prices p ON p.id = u.price_id
    WHERE u.created_at < until
    GROUP BY 1, 2, 3, 4, 5, 6, 7, 8;
    DELETE FROM usage_records WHERE created_at < until;
    GET DIAGNOSTICS moved = ROW_COUNT;
    UPDATE usage_retention SET detail_from = until;
    RETURN moved;
END
$$;
REVOKE ALL ON FUNCTION usage_rollup(timestamptz) FROM PUBLIC;

-- Budgets also count the rolled-up days inside their period ('total' budgets reach back to them).
CREATE OR REPLACE FUNCTION budget_spent(b budgets, OUT micros bigint, OUT tokens bigint)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    WITH since AS (
        SELECT budget_period_start(b.period, now()) AS t,
               (SELECT detail_from FROM usage_retention) AS wm
    ),
    used AS (
        SELECT coalesce(sum(u.cost_micros), 0) AS m, coalesce(sum(u.tokens_in + u.tokens_out), 0) AS k
        FROM usage_records u, since
        WHERE u.tenant_id = b.tenant_id AND u.created_at >= since.t
          AND (b.scope = 'instance'
               OR (b.scope = 'workspace' AND u.workspace_id = b.workspace_id)
               OR (b.scope = 'user' AND u.user_id = b.user_id)
               OR (b.scope = 'agent' AND u.agent_id = b.agent_id))
    ),
    rolled AS (
        SELECT coalesce(sum(d.cost_micros), 0) AS m, coalesce(sum(d.tokens_in + d.tokens_out), 0) AS k
        FROM usage_daily d, since
        WHERE d.tenant_id = b.tenant_id
          AND (since.t = '-infinity' OR d.day >= (since.t AT TIME ZONE 'UTC')::date)
          AND (b.scope = 'instance'
               OR (b.scope = 'workspace' AND d.workspace_id = b.workspace_id)
               OR (b.scope = 'user' AND d.user_id = b.user_id)
               OR (b.scope = 'agent' AND d.agent_id = b.agent_id))
    ),
    held AS (
        SELECT coalesce(sum(r.micros), 0) AS m, coalesce(sum(r.tokens), 0) AS k
        FROM budget_reservations r
        WHERE r.tenant_id = b.tenant_id AND r.expires_at > now()
          AND (b.scope = 'instance'
               OR (b.scope = 'workspace' AND r.workspace_id = b.workspace_id)
               OR (b.scope = 'user' AND r.user_id = b.user_id)
               OR (b.scope = 'agent' AND r.agent_id = b.agent_id))
    )
    SELECT (used.m + rolled.m + held.m)::bigint, (used.k + rolled.k + held.k)::bigint
    FROM used, rolled, held
$$;
REVOKE ALL ON FUNCTION budget_spent(budgets) FROM PUBLIC;
