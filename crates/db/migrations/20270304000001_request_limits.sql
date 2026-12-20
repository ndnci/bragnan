-- What one request may use, and deep research (ADR-0098). The person gives a request a budget or
-- asks for a deep research; a request that reaches a limit waits for them instead of ending.

ALTER TABLE runs
    -- The most it may cost, its helpers included, and how long it may work: chosen by the person.
    ADD COLUMN budget_micros   bigint CHECK (budget_micros > 0),
    ADD COLUMN time_limit_min  integer CHECK (time_limit_min BETWEEN 1 AND 10080),
    -- Who turned deep research on; `never`: the person turned it off, and the assistant does not
    -- turn it on again; NULL: an ordinary request.
    ADD COLUMN research        text CHECK (research IN ('person', 'agent', 'never')),
    ADD COLUMN research_reason text CHECK (char_length(research_reason) <= 500),
    -- How many times the person gave it the limits of the instance again.
    ADD COLUMN rounds          smallint NOT NULL DEFAULT 0 CHECK (rounds >= 0),
    -- Time spent working: neither paused nor waiting for the person.
    ADD COLUMN worked_ms       bigint NOT NULL DEFAULT 0 CHECK (worked_ms >= 0),
    -- Stopped by a limit, the person asked for what it has: it only writes its conclusion.
    ADD COLUMN conclude        boolean NOT NULL DEFAULT false,
    -- The step of the main agent a helper works for: taken up again after a pause or a restart.
    ADD COLUMN parent_step_id  uuid REFERENCES run_steps(id) ON DELETE SET NULL;
CREATE INDEX runs_parent_step_idx ON runs (parent_step_id) WHERE parent_step_id IS NOT NULL;

-- Notes that stand for the first `upto` turns of a long run in what its model is sent. The turns
-- themselves stay: rules and counts still read all of them.
CREATE TABLE run_notes (
    run_id     uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    upto       integer NOT NULL CHECK (upto > 0),
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    content    text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 60000),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, upto)
);
ALTER TABLE run_notes ENABLE ROW LEVEL SECURITY;
CREATE POLICY run_notes_owner ON run_notes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT, INSERT ON run_notes TO bragnan_app;

-- What a long request reports on the way. `sent_at`: when it left for the chat the request came from.
CREATE TABLE run_reports (
    id         uuid PRIMARY KEY,
    run_id     uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    content    text NOT NULL CHECK (char_length(content) BETWEEN 1 AND 2000),
    created_at timestamptz NOT NULL DEFAULT now(),
    sent_at    timestamptz
);
CREATE INDEX run_reports_run_idx ON run_reports (run_id, created_at);
CREATE INDEX run_reports_pending_idx ON run_reports (created_at) WHERE sent_at IS NULL;
ALTER TABLE run_reports ENABLE ROW LEVEL SECURITY;
CREATE POLICY run_reports_own ON run_reports FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT ON run_reports TO bragnan_app;

-- ── The capability (ADR-0096) ───────────────────────────────────────────────────────────────

-- The check of ADR-0096 has the name PostgreSQL gives a check on one column.
ALTER TABLE roles DROP CONSTRAINT roles_capabilities_check;
ALTER TABLE roles ADD CONSTRAINT roles_capabilities_known CHECK (capabilities <@ ARRAY[
    'owners', 'people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
    'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
    'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']);

CREATE OR REPLACE FUNCTION create_provided_roles(p_tenant uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    INSERT INTO roles (tenant_id, key, name, capabilities)
    SELECT p_tenant, r.key, r.name, r.capabilities
    FROM (VALUES
        ('owner', 'Owner', ARRAY[
            'owners', 'people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('administrator', 'Administrator', ARRAY[
            'people', 'roles', 'audit', 'models', 'limits', 'features', 'apps', 'connections', 'server',
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('manager', 'Manager', ARRAY[
            'people', 'audit', 'limits',
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('member', 'Member', ARRAY[
            'ask', 'write', 'automations', 'deep_research', 'code', 'code_online', 'workshop', 'browser', 'media',
            'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments']),
        ('restricted', 'Restricted member', ARRAY['ask', 'write']),
        ('guest', 'Guest', ARRAY[]::text[])
    ) AS r(key, name, capabilities)
$$;

-- The provided roles that use everything, and the roles of an instance that did too: without it,
-- someone who looks after people could no longer give the Member role, which would be above theirs.
ALTER TABLE roles DISABLE TRIGGER roles_guard;
UPDATE roles SET capabilities = capabilities || ARRAY['deep_research']
 WHERE capabilities @> ARRAY['ask', 'write', 'automations', 'code', 'code_online', 'workshop', 'browser', 'media',
                             'connect', 'own_models', 'publish', 'api', 'share_links', 'cards', 'payments'];
ALTER TABLE roles ENABLE TRIGGER roles_guard;

CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research') THEN 'models'
        ELSE 'server' END
$$;

-- ── What a request spent, and what it may ───────────────────────────────────────────────────

-- What a request and its helpers cost so far, with what is held for the calls being made.
CREATE FUNCTION request_spent(p_root uuid) RETURNS bigint
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((SELECT sum(u.cost_micros) FROM usage_records u JOIN runs x ON x.id = u.run_id
                      WHERE x.id = p_root OR x.parent_run_id = p_root), 0)::bigint
         + coalesce((SELECT sum(h.micros) FROM budget_reservations h JOIN runs x ON x.id = h.run_id
                      WHERE x.id = p_root OR x.parent_run_id = p_root), 0)::bigint
$$;
REVOKE ALL ON FUNCTION request_spent(uuid) FROM PUBLIC;

-- As in 20270302000001_roles.sql, and the budget the person gave the request: scope `run`, the one
-- they can raise themselves.
CREATE OR REPLACE FUNCTION budget_reserve(p_run uuid, p_micros bigint, p_tokens bigint)
RETURNS TABLE (reservation_id uuid, budget_id uuid, scope text, period text, limit_micros bigint,
               limit_tokens bigint, spent_micros bigint, spent_tokens bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    r runs%ROWTYPE;
    b budgets%ROWTYPE;
    v_role roles%ROWTYPE;
    s record;
    v_root uuid;
    v_own bigint;
    v_spent bigint;
BEGIN
    SELECT * INTO r FROM runs WHERE id = p_run AND tenant_id = app_tenant() AND user_id = app_user();
    IF NOT FOUND THEN
        RAISE EXCEPTION 'run not found' USING ERRCODE = '42501';
    END IF;
    DELETE FROM budget_reservations WHERE tenant_id = r.tenant_id AND expires_at <= now();
    SELECT ro.* INTO v_role FROM users u JOIN roles ro ON ro.id = u.role_id WHERE u.id = r.user_id;
    v_root := coalesce(r.parent_run_id, r.id);
    -- Asked to conclude, it may write its conclusion whatever it spent.
    SELECT CASE WHEN x.conclude THEN NULL ELSE x.budget_micros END INTO v_own FROM runs x WHERE x.id = v_root;
    -- Serialize concurrent reservations against the same limits.
    IF v_role.limit_micros IS NOT NULL OR v_role.run_micros IS NOT NULL OR v_own IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('bragnan.role_limit:' || r.user_id, 0));
    END IF;
    PERFORM 1 FROM budgets x WHERE x.id IN (SELECT y.id FROM budgets_for_run(r) y) ORDER BY x.id FOR UPDATE;
    FOR b IN SELECT * FROM budgets_for_run(r) LOOP
        CONTINUE WHEN NOT b.hard_stop;
        SELECT * INTO s FROM budget_spent(b);
        IF (b.limit_micros IS NOT NULL AND s.micros + p_micros > b.limit_micros)
           OR (b.limit_tokens IS NOT NULL AND s.tokens + p_tokens > b.limit_tokens) THEN
            RETURN QUERY SELECT NULL::uuid, b.id, b.scope::text, b.period::text, b.limit_micros, b.limit_tokens,
                                s.micros, s.tokens;
            RETURN;
        END IF;
    END LOOP;
    IF v_role.limit_micros IS NOT NULL THEN
        b := role_budget(r.tenant_id, r.user_id, v_role);
        SELECT * INTO s FROM budget_spent(b);
        IF s.micros + p_micros > v_role.limit_micros THEN
            RETURN QUERY SELECT NULL::uuid, v_role.id, 'role', v_role.limit_period::text, v_role.limit_micros,
                                NULL::bigint, s.micros, s.tokens;
            RETURN;
        END IF;
    END IF;
    IF v_role.run_micros IS NOT NULL OR v_own IS NOT NULL THEN
        v_spent := request_spent(v_root);
        -- The role's first: raising their own budget would change nothing.
        IF v_spent + p_micros > v_role.run_micros THEN
            RETURN QUERY SELECT NULL::uuid, v_role.id, 'request', 'total', v_role.run_micros, NULL::bigint,
                                v_spent, 0::bigint;
            RETURN;
        END IF;
        IF v_spent + p_micros > v_own THEN
            RETURN QUERY SELECT NULL::uuid, v_root, 'run', 'total', v_own, NULL::bigint, v_spent, 0::bigint;
            RETURN;
        END IF;
    END IF;
    reservation_id := gen_random_uuid();
    INSERT INTO budget_reservations (id, tenant_id, workspace_id, user_id, agent_id, run_id, micros, tokens, expires_at)
    VALUES (reservation_id, r.tenant_id, r.workspace_id, r.user_id, r.agent_id, r.id, p_micros, p_tokens,
            now() + interval '15 minutes');
    RETURN QUERY SELECT reservation_id, NULL::uuid, NULL::text, NULL::text,
                        NULL::bigint, NULL::bigint, NULL::bigint, NULL::bigint;
END $$;
