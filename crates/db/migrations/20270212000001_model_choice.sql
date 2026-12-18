-- Choosing a model per message, and the performance models for code (ADR-0076).

-- ── Who may choose ──────────────────────────────────────────────────────────
-- `off`: nobody chooses; `all`: any model the person may use; `list`: only the models named in
-- `model_choice_models` (model ids, whatever provider the person reaches them through).
-- The instance's setting (administrators) applies everywhere; a shared space's (its owners and
-- administrators) applies on top of it for work in that space. Personal spaces have none.
ALTER TABLE instance_settings
    ADD COLUMN model_choice text NOT NULL DEFAULT 'all' CHECK (model_choice IN ('off', 'all', 'list')),
    ADD COLUMN model_choice_models text[] NOT NULL DEFAULT '{}'
        CHECK (cardinality(model_choice_models) <= 200),
    -- Use the performance profile's models when the assistant writes code.
    ADD COLUMN code_on_performance boolean NOT NULL DEFAULT true;

CREATE FUNCTION set_model_choice(p_mode text, p_models text[]) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can say who chooses models' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET model_choice = p_mode, model_choice_models = p_models, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_model_choice(text, text[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_model_choice(text, text[]) TO bragnan_app;

CREATE FUNCTION set_code_on_performance(p_on boolean) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change this' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET code_on_performance = p_on, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_code_on_performance(boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_code_on_performance(boolean) TO bragnan_app;

-- Whether anyone in the tenant has performance models of their own or of a space, or the host's
-- provider names one (ADR-0050): without any, the setting above changes nothing. Administrators
-- only, and only a yes or no: nobody's routes are shown.
CREATE FUNCTION performance_models_configured() RETURNS boolean
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can ask this' USING ERRCODE = '42501';
    END IF;
    RETURN EXISTS (SELECT 1 FROM model_routes r
                    WHERE r.tenant_id = app_tenant() AND r.profile = 'performance' AND NOT r.light)
        OR EXISTS (SELECT 1 FROM model_providers p
                    WHERE p.tenant_id = app_tenant() AND p.managed AND p.enabled
                      AND p.profile_models ? 'performance');
END $$;
REVOKE ALL ON FUNCTION performance_models_configured() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION performance_models_configured() TO bragnan_app;

ALTER TABLE workspaces
    ADD COLUMN model_choice text NOT NULL DEFAULT 'off' CHECK (model_choice IN ('off', 'all', 'list')),
    ADD COLUMN model_choice_models text[] NOT NULL DEFAULT '{}'
        CHECK (cardinality(model_choice_models) <= 200),
    -- A personal space follows the instance: it has no setting of its own.
    ADD CONSTRAINT workspaces_model_choice_shared
        CHECK (kind <> 'personal' OR (model_choice = 'off' AND model_choice_models = '{}'));
-- Changed by the space's owners and administrators (policy workspaces_admin_update).
GRANT UPDATE (model_choice, model_choice_models) ON workspaces TO bragnan_app;

-- ── A person's kept choice ──────────────────────────────────────────────────
-- The model a person chose for every message, until they change it. The provider is not a
-- foreign key: when it goes, the next message says so and the choice is cleared, instead of the
-- choice vanishing without a word.
CREATE TABLE model_choices (
    user_id      uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    provider_id  uuid NOT NULL,
    model        text NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE model_choices ENABLE ROW LEVEL SECURITY;
CREATE POLICY model_choices_own ON model_choices FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON model_choices TO bragnan_app;

-- ── What a run was given ────────────────────────────────────────────────────
-- The model the person chose, for this message (`message`) or for every message (`kept`), and the
-- space whose setting allowed it. Checked again when the run starts.
ALTER TABLE runs
    ADD COLUMN chosen_provider_id  uuid,
    ADD COLUMN chosen_model        text CHECK (char_length(chosen_model) BETWEEN 1 AND 200),
    ADD COLUMN model_chosen_by     text CHECK (model_chosen_by IN ('message', 'kept')),
    ADD COLUMN choice_workspace_id uuid,
    -- Why the run moved to the performance models: it wrote code (`writes_code`), or it is a
    -- helper started for code (`code_helper`).
    ADD COLUMN performance_reason  text CHECK (performance_reason IN ('writes_code', 'code_helper')),
    ADD CONSTRAINT runs_model_choice_whole CHECK (
        (chosen_provider_id IS NULL) = (chosen_model IS NULL)
        AND (chosen_model IS NULL) = (model_chosen_by IS NULL)
        AND (chosen_model IS NULL) = (choice_workspace_id IS NULL));
