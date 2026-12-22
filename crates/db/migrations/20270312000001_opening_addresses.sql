-- Opening an address the request was never given asks by a setting of its own (ADR-0109), apart from
-- sending something out. An instance keeps what it had chosen for both.

ALTER TABLE instance_settings ADD COLUMN ask_open boolean NOT NULL DEFAULT true;
UPDATE instance_settings SET ask_open = ask_outside;

DROP FUNCTION app_autonomy();
CREATE FUNCTION app_autonomy(OUT free boolean, OUT ask_pay boolean, OUT ask_reveal boolean,
                             OUT ask_erase boolean, OUT ask_outside boolean, OUT ask_open boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((SELECT role_is_free(r) FROM users u JOIN roles r ON r.id = u.role_id
                      WHERE u.id = app_user() AND u.tenant_id = app_tenant()), false),
           s.ask_pay, s.ask_reveal, s.ask_erase, s.ask_outside, s.ask_open
      FROM instance_settings s
$$;
REVOKE ALL ON FUNCTION app_autonomy() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_autonomy() TO bragnan_app;

DROP FUNCTION set_instance_autonomy(text, text, boolean, boolean, boolean, boolean);
CREATE FUNCTION set_instance_autonomy(p_admins text, p_others text, p_pay boolean, p_reveal boolean,
                                      p_erase boolean, p_outside boolean, p_open boolean) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_can('features') THEN
        RAISE EXCEPTION 'your role does not let you change how free the assistant is' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET autonomy_admins = p_admins, autonomy_others = p_others, ask_pay = p_pay,
           ask_reveal = p_reveal, ask_erase = p_erase, ask_outside = p_outside, ask_open = p_open,
           updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_instance_autonomy(text, text, boolean, boolean, boolean, boolean, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_instance_autonomy(text, text, boolean, boolean, boolean, boolean, boolean) TO bragnan_app;

-- The site of the address an approval is about; `site` accepts it for the rest of the request.
ALTER TABLE approvals ADD COLUMN site text,
    DROP CONSTRAINT approvals_reason_check,
    ADD CONSTRAINT approvals_reason_check CHECK (reason IN ('outside_content', 'unknown_address')),
    DROP CONSTRAINT approvals_remember_check,
    ADD CONSTRAINT approvals_remember_check
        CHECK (remember IS NULL OR remember IN ('once', 'day', 'always') OR (remember = 'site' AND site IS NOT NULL));
