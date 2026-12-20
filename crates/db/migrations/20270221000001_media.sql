-- Creating images, videos, music, sound effects and spoken files (ADR-0086).

-- ── Which models create what ────────────────────────────────────────────────
-- Ordered models for one kind of creation: position 0 is used first, the next ones when it fails.
-- Owned by a person or by a space (shared default for its members), as `model_routes`. Without
-- any, the first connected provider that makes it is used.
CREATE TABLE media_routes (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid REFERENCES users(id) ON DELETE CASCADE,
    workspace_id  uuid,
    makes         text NOT NULL CHECK (makes IN ('image', 'video', 'music', 'sound', 'speech')),
    position      smallint NOT NULL CHECK (position BETWEEN 0 AND 4),
    provider_id   uuid NOT NULL REFERENCES model_providers(id) ON DELETE CASCADE,
    model         text NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((user_id IS NULL) <> (workspace_id IS NULL)),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX media_routes_user_slot ON media_routes (user_id, makes, position) WHERE user_id IS NOT NULL;
CREATE UNIQUE INDEX media_routes_ws_slot ON media_routes (workspace_id, makes, position) WHERE workspace_id IS NOT NULL;

ALTER TABLE media_routes ENABLE ROW LEVEL SECURITY;
CREATE POLICY media_routes_read ON media_routes FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR workspace_id = ANY (app_workspaces())));
CREATE POLICY media_routes_user_write ON media_routes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY media_routes_ws_write ON media_routes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id IS NOT NULL
           AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
    WITH CHECK (tenant_id = app_tenant() AND workspace_id IS NOT NULL
                AND app_workspace_role(workspace_id) IN ('owner', 'admin'));
GRANT SELECT, INSERT, UPDATE, DELETE ON media_routes TO bragnan_app;

-- ── What is being created ───────────────────────────────────────────────────
-- One row per call of a creating tool. A video takes minutes at the service: its task is kept
-- here, so that a worker that stops is followed by another one instead of paying twice.
CREATE TABLE media_jobs (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    run_id          uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    -- The tool call: the same one is never sent twice.
    call_key        text NOT NULL,
    makes           text NOT NULL CHECK (makes IN ('image', 'video', 'music', 'sound', 'speech')),
    provider_id     uuid REFERENCES model_providers(id) ON DELETE SET NULL,
    model           text NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    -- `sending` (asked, no answer yet), `working` (the service works on `task`), `done`, `failed`.
    status          text NOT NULL DEFAULT 'sending' CHECK (status IN ('sending', 'working', 'done', 'failed')),
    -- The service's reference for the task; never a secret.
    task            jsonb,
    -- Held on the budgets until the cost is known.
    reservation_id  uuid,
    files           uuid[] NOT NULL DEFAULT '{}',
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, call_key),
    CHECK ((status = 'working') <= (task IS NOT NULL))
);
CREATE INDEX media_jobs_user ON media_jobs (tenant_id, user_id, created_at);

ALTER TABLE media_jobs ENABLE ROW LEVEL SECURITY;
CREATE POLICY media_jobs_own ON media_jobs FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON media_jobs TO bragnan_app;

-- ── What it costs ───────────────────────────────────────────────────────────
-- A model that creates is billed by what it makes: per image, per second, per file or per
-- thousand characters read aloud, besides or instead of tokens.
ALTER TABLE model_prices
    ADD COLUMN unit text CHECK (unit IN ('image', 'second', 'file', 'thousand_characters')),
    -- Millionths of the currency unit for one unit.
    ADD COLUMN per_unit bigint CHECK (per_unit >= 0),
    ADD CONSTRAINT model_prices_unit_whole CHECK ((unit IS NULL) = (per_unit IS NULL));
ALTER TABLE usage_records
    ADD COLUMN unit text CHECK (unit IN ('image', 'second', 'file', 'thousand_characters')),
    ADD COLUMN units bigint CHECK (units >= 0),
    ADD CONSTRAINT usage_records_unit_whole CHECK ((unit IS NULL) = (units IS NULL));

-- A video may take longer to make than a hold lasts: it is kept while the task is followed.
CREATE FUNCTION budget_keep(p_run uuid, p_reservation uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    UPDATE budget_reservations SET expires_at = now() + interval '15 minutes'
     WHERE id = p_reservation AND run_id = p_run AND tenant_id = app_tenant() AND user_id = app_user()
$$;
REVOKE ALL ON FUNCTION budget_keep(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION budget_keep(uuid, uuid) TO bragnan_app;

-- ── Providers that only create ──────────────────────────────────────────────
-- A service that only makes images or sounds never answers a message, and connecting one is not
-- having a model of one's own to think with.
ALTER TABLE model_providers
    ADD COLUMN thinks boolean NOT NULL GENERATED ALWAYS AS (kind NOT IN ('fal','replicate','bfl','stability','elevenlabs','runway','luma','ideogram','recraft')) STORED;

-- As before, with the models that create, and without the services that only create.
CREATE OR REPLACE FUNCTION provider_sharing_impact(p_provider uuid)
RETURNS TABLE (people bigint, by_default bigint, workspaces bigint, voice bigint)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can see what a provider is used for' USING ERRCODE = '42501';
    END IF;
    RETURN QUERY WITH routes AS (
        SELECT r.user_id, r.workspace_id FROM model_routes r
         WHERE r.tenant_id = app_tenant() AND r.provider_id = p_provider
        UNION ALL
        SELECT m.user_id, m.workspace_id FROM media_routes m
         WHERE m.tenant_id = app_tenant() AND m.provider_id = p_provider
    ) SELECT
        (SELECT count(DISTINCT r.user_id) FROM routes r JOIN users u ON u.id = r.user_id
          WHERE r.user_id <> app_user() AND u.disabled_at IS NULL),
        -- Same order as the choice made for a run: the shared default, else the oldest shared one.
        (SELECT count(*) FROM users u
          WHERE u.tenant_id = app_tenant() AND u.id <> app_user() AND u.disabled_at IS NULL
            AND NOT EXISTS (SELECT 1 FROM model_providers o
                             WHERE o.owner_user_id = u.id AND o.enabled AND o.thinks)
            AND p_provider = (SELECT s.id FROM model_providers s
                               WHERE s.tenant_id = app_tenant() AND s.owner_user_id IS NULL AND s.enabled
                                 AND s.thinks
                               ORDER BY s.is_default DESC, s.created_at LIMIT 1)),
        (SELECT count(DISTINCT r.workspace_id) FROM routes r
          WHERE EXISTS (SELECT 1 FROM memberships m
                         WHERE m.workspace_id = r.workspace_id AND m.user_id <> app_user())),
        (SELECT count(*) FROM voice_settings v JOIN users u ON u.id = v.user_id
          WHERE v.tenant_id = app_tenant() AND v.provider_id = p_provider AND v.mode = 'provider'
            AND v.user_id <> app_user() AND u.disabled_at IS NULL);
END $$;
