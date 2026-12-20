-- How much the assistant does without asking (ADR-0097). An instance says it for the people who run
-- it and for the others, and keeps a short list of what always asks. A role of the instance may say
-- otherwise for those who have it.

ALTER TABLE instance_settings
    ADD COLUMN autonomy_admins text NOT NULL DEFAULT 'careful' CHECK (autonomy_admins IN ('careful', 'free')),
    ADD COLUMN autonomy_others text NOT NULL DEFAULT 'careful' CHECK (autonomy_others IN ('careful', 'free')),
    -- What asks even where the assistant is free.
    ADD COLUMN ask_pay     boolean NOT NULL DEFAULT true,
    ADD COLUMN ask_reveal  boolean NOT NULL DEFAULT true,
    ADD COLUMN ask_erase   boolean NOT NULL DEFAULT true,
    ADD COLUMN ask_outside boolean NOT NULL DEFAULT true;

-- NULL follows the instance. The provided roles always do.
ALTER TABLE roles ADD COLUMN autonomy text CHECK (autonomy IN ('careful', 'free')),
    ADD CONSTRAINT provided_roles_follow CHECK (key IS NULL OR autonomy IS NULL);
GRANT INSERT (autonomy), UPDATE (autonomy) ON roles TO bragnan_app;

-- Whether the assistant of a person with role `r` acts without asking.
CREATE FUNCTION role_is_free(r roles) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce(r.autonomy, (
        SELECT CASE WHEN r.capabilities && ARRAY['owners', 'people', 'roles', 'audit', 'models', 'limits',
                                                 'features', 'apps', 'connections', 'server']
                    THEN s.autonomy_admins ELSE s.autonomy_others END
          FROM instance_settings s), 'careful') = 'free'
$$;
REVOKE ALL ON FUNCTION role_is_free(roles) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION role_is_free(roles) TO bragnan_app;

-- Nobody gives a freer role than their own, unless they decide for the whole instance.
CREATE OR REPLACE FUNCTION app_holds(r roles) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((
        SELECT r.tenant_id = m.tenant_id
           AND r.capabilities <@ m.capabilities
           AND (r.autonomy IS DISTINCT FROM 'free' OR 'features' = ANY (m.capabilities) OR role_is_free(m))
           AND (m.limit_micros IS NULL OR coalesce(role_daily_micros(r) <= role_daily_micros(m), false))
           AND (m.run_micros IS NULL OR coalesce(r.run_micros <= m.run_micros, false))
           AND (m.runs_at_once IS NULL OR coalesce(r.runs_at_once <= m.runs_at_once, false))
        FROM users u JOIN roles m ON m.id = u.role_id
        WHERE u.id = app_user() AND u.tenant_id = app_tenant()), false)
$$;

-- What the policy reads before each call, for the person of this transaction.
CREATE FUNCTION app_autonomy(OUT free boolean, OUT ask_pay boolean, OUT ask_reveal boolean,
                             OUT ask_erase boolean, OUT ask_outside boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((SELECT role_is_free(r) FROM users u JOIN roles r ON r.id = u.role_id
                      WHERE u.id = app_user() AND u.tenant_id = app_tenant()), false),
           s.ask_pay, s.ask_reveal, s.ask_erase, s.ask_outside
      FROM instance_settings s
$$;
REVOKE ALL ON FUNCTION app_autonomy() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_autonomy() TO bragnan_app;

CREATE FUNCTION set_instance_autonomy(p_admins text, p_others text, p_pay boolean, p_reveal boolean,
                                      p_erase boolean, p_outside boolean) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_can('features') THEN
        RAISE EXCEPTION 'your role does not let you change how free the assistant is' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET autonomy_admins = p_admins, autonomy_others = p_others, ask_pay = p_pay,
           ask_reveal = p_reveal, ask_erase = p_erase, ask_outside = p_outside, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_instance_autonomy(text, text, boolean, boolean, boolean, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_instance_autonomy(text, text, boolean, boolean, boolean, boolean) TO bragnan_app;
