-- Model prices, usage accounting, model profiles and budgets (P-003..P-006, ADR-0010).
--
-- Prices are entered by people (never invented by Bragnan) and dated: a usage record keeps the
-- price it was computed with. Budget checks need totals across users (workspace, instance), so they
-- run in SECURITY DEFINER functions that only ever act for the calling user's own run.

-- ── Instance currency ────────────────────────────────────────────────────────

ALTER TABLE instance_settings
    ADD COLUMN currency text NOT NULL DEFAULT 'USD' CHECK (currency ~ '^[A-Z]{3}$');

CREATE FUNCTION set_instance_currency(p_currency text) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change the currency' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET currency = p_currency, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_instance_currency(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_instance_currency(text) TO bragnan_app;

-- ── Prices (P-003) ───────────────────────────────────────────────────────────

CREATE TABLE model_prices (
    id                     uuid PRIMARY KEY,
    tenant_id              uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    provider_id            uuid NOT NULL REFERENCES model_providers(id) ON DELETE CASCADE,
    model                  text NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    currency               text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    -- Millionths of the currency unit per million tokens.
    input_per_mtok         bigint NOT NULL CHECK (input_per_mtok >= 0),
    output_per_mtok        bigint NOT NULL CHECK (output_per_mtok >= 0),
    cached_input_per_mtok  bigint CHECK (cached_input_per_mtok >= 0),
    effective_from         timestamptz NOT NULL DEFAULT now(),
    note                   text CHECK (note IS NULL OR char_length(note) <= 200),
    created_by             uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at             timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX model_prices_lookup ON model_prices (provider_id, model, effective_from DESC);

-- ── Usage (P-005) ────────────────────────────────────────────────────────────

CREATE TABLE usage_records (
    id                 uuid PRIMARY KEY,
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id       uuid NOT NULL,
    user_id            uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    agent_id           uuid,
    run_id             uuid REFERENCES runs(id) ON DELETE SET NULL,
    step_id            uuid,
    provider_id        uuid REFERENCES model_providers(id) ON DELETE SET NULL,
    model              text NOT NULL,
    tokens_in          bigint NOT NULL DEFAULT 0 CHECK (tokens_in >= 0),
    tokens_out         bigint NOT NULL DEFAULT 0 CHECK (tokens_out >= 0),
    cached_tokens      bigint NOT NULL DEFAULT 0 CHECK (cached_tokens >= 0),
    reasoning_tokens   bigint NOT NULL DEFAULT 0 CHECK (reasoning_tokens >= 0),
    -- True when the provider did not report usage and Bragnan estimated it.
    estimated          boolean NOT NULL DEFAULT false,
    -- NULL when no price is known for the model at that time.
    cost_micros        bigint CHECK (cost_micros >= 0),
    currency           text NOT NULL,
    price_id           uuid REFERENCES model_prices(id) ON DELETE SET NULL,
    created_at         timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX usage_records_user_time ON usage_records (tenant_id, user_id, created_at);
CREATE INDEX usage_records_ws_time ON usage_records (tenant_id, workspace_id, created_at);
CREATE INDEX usage_records_agent_time ON usage_records (tenant_id, agent_id, created_at);
CREATE INDEX usage_records_tenant_time ON usage_records (tenant_id, created_at);

-- ── Profiles and routes (P-004) ──────────────────────────────────────────────

CREATE TYPE model_profile AS ENUM ('economical', 'balanced', 'performance', 'local_private');

-- NULL: follow the workspace's profile (or 'balanced').
ALTER TABLE users ADD COLUMN model_profile model_profile;
ALTER TABLE workspaces ADD COLUMN model_profile model_profile;

-- Ordered models for a profile: position 0 is used first; later positions are the explicit
-- fallbacks, tried only when the previous one fails before answering. Owned by a user or by a
-- workspace (shared default for its members).
CREATE TABLE model_routes (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid REFERENCES users(id) ON DELETE CASCADE,
    workspace_id  uuid,
    profile       model_profile NOT NULL,
    position      smallint NOT NULL CHECK (position BETWEEN 0 AND 4),
    provider_id   uuid NOT NULL REFERENCES model_providers(id) ON DELETE CASCADE,
    model         text NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((user_id IS NULL) <> (workspace_id IS NULL)),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX model_routes_user_slot ON model_routes (user_id, profile, position) WHERE user_id IS NOT NULL;
CREATE UNIQUE INDEX model_routes_ws_slot ON model_routes (workspace_id, profile, position) WHERE workspace_id IS NOT NULL;

-- ── Budgets (P-006) ──────────────────────────────────────────────────────────

CREATE TYPE budget_scope AS ENUM ('instance', 'workspace', 'user', 'agent');
CREATE TYPE budget_period AS ENUM ('day', 'week', 'month', 'total');

CREATE TABLE budgets (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    scope          budget_scope NOT NULL,
    workspace_id   uuid,
    user_id        uuid REFERENCES users(id) ON DELETE CASCADE,
    agent_id       uuid REFERENCES agents(id) ON DELETE CASCADE,
    period         budget_period NOT NULL,
    limit_micros   bigint CHECK (limit_micros > 0),
    limit_tokens   bigint CHECK (limit_tokens > 0),
    alert_percent  smallint NOT NULL DEFAULT 80 CHECK (alert_percent BETWEEN 1 AND 100),
    -- Hard budgets stop work before it would go over; soft ones only alert.
    hard_stop      boolean NOT NULL DEFAULT true,
    -- Set by an administrator for someone else: only administrators may change it.
    set_by_admin   boolean NOT NULL DEFAULT false,
    created_by     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (limit_micros IS NOT NULL OR limit_tokens IS NOT NULL),
    CHECK (
        (scope = 'instance'  AND workspace_id IS NULL AND user_id IS NULL AND agent_id IS NULL) OR
        (scope = 'workspace' AND workspace_id IS NOT NULL AND user_id IS NULL AND agent_id IS NULL) OR
        (scope = 'user'      AND user_id IS NOT NULL AND workspace_id IS NULL AND agent_id IS NULL) OR
        (scope = 'agent'     AND agent_id IS NOT NULL AND workspace_id IS NULL AND user_id IS NULL)
    ),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX budgets_tenant ON budgets (tenant_id, scope);

-- Money and tokens held for a model call in progress. Settled (deleted) when the call's usage is
-- recorded; expired holds no longer count (a crashed worker cannot block a budget forever).
CREATE TABLE budget_reservations (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    user_id       uuid NOT NULL,
    agent_id      uuid,
    run_id        uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    micros        bigint NOT NULL CHECK (micros >= 0),
    tokens        bigint NOT NULL CHECK (tokens >= 0),
    expires_at    timestamptz NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX budget_reservations_tenant ON budget_reservations (tenant_id, expires_at);

-- One alert per budget, period and level.
CREATE TABLE budget_alerts (
    budget_id     uuid NOT NULL REFERENCES budgets(id) ON DELETE CASCADE,
    period_start  timestamptz NOT NULL,
    level         text NOT NULL CHECK (level IN ('alert', 'exceeded')),
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (budget_id, period_start, level)
);

-- Start of the budget period containing `at`, in UTC ('total' has no start).
CREATE FUNCTION budget_period_start(p budget_period, at timestamptz) RETURNS timestamptz
LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE p
        WHEN 'day'   THEN date_trunc('day',   at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'
        WHEN 'week'  THEN date_trunc('week',  at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'
        WHEN 'month' THEN date_trunc('month', at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'
        ELSE '-infinity'::timestamptz
    END
$$;

-- Spent (recorded usage) plus held (live reservations) for a budget in its current period.
CREATE FUNCTION budget_spent(b budgets, OUT micros bigint, OUT tokens bigint)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    WITH since AS (SELECT budget_period_start(b.period, now()) AS t),
    used AS (
        SELECT coalesce(sum(u.cost_micros), 0) AS m, coalesce(sum(u.tokens_in + u.tokens_out), 0) AS k
        FROM usage_records u, since
        WHERE u.tenant_id = b.tenant_id AND u.created_at >= since.t
          AND (b.scope = 'instance'
               OR (b.scope = 'workspace' AND u.workspace_id = b.workspace_id)
               OR (b.scope = 'user' AND u.user_id = b.user_id)
               OR (b.scope = 'agent' AND u.agent_id = b.agent_id))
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
    SELECT (used.m + held.m)::bigint, (used.k + held.k)::bigint FROM used, held
$$;
REVOKE ALL ON FUNCTION budget_spent(budgets) FROM PUBLIC;

-- Budgets that apply to a run: its instance, workspace, user and agent.
CREATE FUNCTION budgets_for_run(r runs) RETURNS SETOF budgets
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT b.* FROM budgets b
    WHERE b.tenant_id = r.tenant_id
      AND (b.scope = 'instance'
           OR (b.scope = 'workspace' AND b.workspace_id = r.workspace_id)
           OR (b.scope = 'user' AND b.user_id = r.user_id)
           OR (b.scope = 'agent' AND b.agent_id = r.agent_id))
    ORDER BY b.id
$$;
REVOKE ALL ON FUNCTION budgets_for_run(runs) FROM PUBLIC;

-- Holds `p_micros` / `p_tokens` for a model call of the caller's own run. Every applicable hard
-- budget must have room (the strictest wins). Returns one row: the reservation id when granted, or
-- NULL with the first budget that refused it.
CREATE FUNCTION budget_reserve(p_run uuid, p_micros bigint, p_tokens bigint)
RETURNS TABLE (reservation_id uuid, budget_id uuid, scope budget_scope, period budget_period,
               limit_micros bigint, limit_tokens bigint, spent_micros bigint, spent_tokens bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r runs%ROWTYPE;
    b budgets%ROWTYPE;
    s record;
BEGIN
    SELECT * INTO r FROM runs WHERE id = p_run AND tenant_id = app_tenant() AND user_id = app_user();
    IF NOT FOUND THEN
        RAISE EXCEPTION 'run not found' USING ERRCODE = '42501';
    END IF;
    DELETE FROM budget_reservations WHERE tenant_id = r.tenant_id AND expires_at <= now();
    -- Serialize concurrent reservations against the same budgets.
    PERFORM 1 FROM budgets x WHERE x.id IN (SELECT y.id FROM budgets_for_run(r) y) ORDER BY x.id FOR UPDATE;
    FOR b IN SELECT * FROM budgets_for_run(r) LOOP
        CONTINUE WHEN NOT b.hard_stop;
        SELECT * INTO s FROM budget_spent(b);
        IF (b.limit_micros IS NOT NULL AND s.micros + p_micros > b.limit_micros)
           OR (b.limit_tokens IS NOT NULL AND s.tokens + p_tokens > b.limit_tokens) THEN
            RETURN QUERY SELECT NULL::uuid, b.id, b.scope, b.period, b.limit_micros, b.limit_tokens,
                                s.micros, s.tokens;
            RETURN;
        END IF;
    END LOOP;
    reservation_id := gen_random_uuid();
    INSERT INTO budget_reservations (id, tenant_id, workspace_id, user_id, agent_id, run_id, micros, tokens, expires_at)
    VALUES (reservation_id, r.tenant_id, r.workspace_id, r.user_id, r.agent_id, r.id, p_micros, p_tokens,
            now() + interval '15 minutes');
    RETURN QUERY SELECT reservation_id, NULL::uuid, NULL::budget_scope, NULL::budget_period,
                        NULL::bigint, NULL::bigint, NULL::bigint, NULL::bigint;
END $$;
REVOKE ALL ON FUNCTION budget_reserve(uuid, bigint, bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION budget_reserve(uuid, bigint, bigint) TO bragnan_app;

-- Releases a hold once the call's usage is recorded (same transaction), and returns the alerts that
-- this usage newly raised (each budget alerts once per period and level).
CREATE FUNCTION budget_settle(p_run uuid, p_reservation uuid)
RETURNS TABLE (budget_id uuid, scope budget_scope, period budget_period, level text,
               limit_micros bigint, limit_tokens bigint, spent_micros bigint, spent_tokens bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r runs%ROWTYPE;
    b budgets%ROWTYPE;
    s record;
    lvl text;
    pct numeric;
BEGIN
    SELECT * INTO r FROM runs WHERE id = p_run AND tenant_id = app_tenant() AND user_id = app_user();
    IF NOT FOUND THEN
        RAISE EXCEPTION 'run not found' USING ERRCODE = '42501';
    END IF;
    IF p_reservation IS NOT NULL THEN
        DELETE FROM budget_reservations WHERE id = p_reservation AND run_id = r.id;
    END IF;
    FOR b IN SELECT * FROM budgets_for_run(r) LOOP
        SELECT * INTO s FROM budget_spent(b);
        pct := greatest(
            CASE WHEN b.limit_micros IS NULL THEN 0 ELSE s.micros::numeric * 100 / b.limit_micros END,
            CASE WHEN b.limit_tokens IS NULL THEN 0 ELSE s.tokens::numeric * 100 / b.limit_tokens END);
        lvl := CASE WHEN pct >= 100 THEN 'exceeded' WHEN pct >= b.alert_percent THEN 'alert' END;
        CONTINUE WHEN lvl IS NULL;
        INSERT INTO budget_alerts (budget_id, period_start, level)
        VALUES (b.id, budget_period_start(b.period, now()), lvl)
        ON CONFLICT DO NOTHING;
        IF FOUND THEN
            RETURN QUERY SELECT b.id, b.scope, b.period, lvl, b.limit_micros, b.limit_tokens, s.micros, s.tokens;
        END IF;
    END LOOP;
END $$;
REVOKE ALL ON FUNCTION budget_settle(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION budget_settle(uuid, uuid) TO bragnan_app;

-- Budgets the caller can see, with what is spent in the current period.
CREATE FUNCTION budget_overview()
RETURNS TABLE (id uuid, spent_micros bigint, spent_tokens bigint, period_start timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT b.id, s.micros, s.tokens, budget_period_start(b.period, now())
    FROM budgets b, LATERAL budget_spent(b) s
    WHERE b.tenant_id = app_tenant()
      AND (b.scope = 'instance'
           OR app_is_instance_admin()
           OR (b.scope = 'workspace' AND b.workspace_id = ANY (app_workspaces()))
           OR (b.scope = 'user' AND b.user_id = app_user())
           OR (b.scope = 'agent' AND b.agent_id IN (SELECT a.id FROM agents a WHERE a.owner_user_id = app_user())))
$$;
REVOKE ALL ON FUNCTION budget_overview() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION budget_overview() TO bragnan_app;

-- ── Row-level security ───────────────────────────────────────────────────────

ALTER TABLE model_prices ENABLE ROW LEVEL SECURITY;
ALTER TABLE usage_records ENABLE ROW LEVEL SECURITY;
ALTER TABLE model_routes ENABLE ROW LEVEL SECURITY;
ALTER TABLE budgets ENABLE ROW LEVEL SECURITY;
ALTER TABLE budget_reservations ENABLE ROW LEVEL SECURITY;
ALTER TABLE budget_alerts ENABLE ROW LEVEL SECURITY;

-- Prices follow their provider: readable when the provider is, writable by whoever manages it.
CREATE POLICY model_prices_read ON model_prices FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM model_providers p WHERE p.id = provider_id));
CREATE POLICY model_prices_write ON model_prices FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND created_by = app_user() AND EXISTS (
        SELECT 1 FROM model_providers p WHERE p.id = provider_id
          AND (p.owner_user_id = app_user() OR (p.owner_user_id IS NULL AND app_is_instance_admin()))));
CREATE POLICY model_prices_delete ON model_prices FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (
        SELECT 1 FROM model_providers p WHERE p.id = provider_id
          AND (p.owner_user_id = app_user() OR (p.owner_user_id IS NULL AND app_is_instance_admin()))));

CREATE POLICY usage_records_own ON usage_records FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_is_instance_admin()));
CREATE POLICY usage_records_insert ON usage_records FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

CREATE POLICY model_routes_read ON model_routes FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR workspace_id = ANY (app_workspaces())));
CREATE POLICY model_routes_user_write ON model_routes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY model_routes_ws_write ON model_routes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id IS NOT NULL
           AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
    WITH CHECK (tenant_id = app_tenant() AND workspace_id IS NOT NULL
                AND app_workspace_role(workspace_id) IN ('owner', 'admin'));

CREATE POLICY budgets_read ON budgets FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (
        scope = 'instance' OR app_is_instance_admin()
        OR (scope = 'workspace' AND workspace_id = ANY (app_workspaces()))
        OR (scope = 'user' AND user_id = app_user())
        OR (scope = 'agent' AND agent_id IN (SELECT a.id FROM agents a WHERE a.owner_user_id = app_user()))));
CREATE POLICY budgets_admin_write ON budgets FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
CREATE POLICY budgets_ws_write ON budgets FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND scope = 'workspace' AND NOT set_by_admin
           AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
    WITH CHECK (tenant_id = app_tenant() AND scope = 'workspace' AND NOT set_by_admin
                AND app_workspace_role(workspace_id) IN ('owner', 'admin'));
CREATE POLICY budgets_self_write ON budgets FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND NOT set_by_admin AND (
        (scope = 'user' AND user_id = app_user())
        OR (scope = 'agent' AND agent_id IN (SELECT a.id FROM agents a WHERE a.owner_user_id = app_user()))))
    WITH CHECK (tenant_id = app_tenant() AND NOT set_by_admin AND (
        (scope = 'user' AND user_id = app_user())
        OR (scope = 'agent' AND agent_id IN (SELECT a.id FROM agents a WHERE a.owner_user_id = app_user()))));

-- Reservations and alerts are only touched by the functions above.
CREATE POLICY budget_alerts_read ON budget_alerts FOR SELECT TO bragnan_app
    USING (EXISTS (SELECT 1 FROM budgets b WHERE b.id = budget_id));

GRANT SELECT, INSERT, DELETE ON model_prices TO bragnan_app;
GRANT SELECT, INSERT ON usage_records TO bragnan_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON model_routes TO bragnan_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON budgets TO bragnan_app;
GRANT SELECT ON budget_alerts TO bragnan_app;

-- ── Column-level write limits (defence in depth) ─────────────────────────────
-- Row policies say *which* rows a user may update; these grants say *which columns*. Without them a
-- bug or an injection could let a user set their own `is_instance_admin`, move a workspace to
-- another tenant or reassign an agent. Credentials change through dedicated functions only.

REVOKE UPDATE ON users FROM bragnan_app;
GRANT UPDATE (display_name, locale, theme, timezone, onboarding_done_at, model_profile, updated_at)
    ON users TO bragnan_app;
REVOKE UPDATE ON workspaces FROM bragnan_app;
GRANT UPDATE (name, agent_to_agent, model_profile) ON workspaces TO bragnan_app;
REVOKE UPDATE ON agents FROM bragnan_app;
GRANT UPDATE (name, halted_at, updated_at) ON agents TO bragnan_app;
