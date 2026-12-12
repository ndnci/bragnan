-- The code sandbox's optional features, turned on or off by an instance administrator in the
-- interface (ADR-0045). NULL: not chosen yet, the environment's initial value applies.
ALTER TABLE instance_settings
    ADD COLUMN sandbox_internet   boolean,
    ADD COLUMN sandbox_browser    boolean,
    ADD COLUMN sandbox_app_builds boolean;

CREATE FUNCTION set_sandbox_features(p_internet boolean, p_browser boolean, p_app_builds boolean)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change the code sandbox' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET sandbox_internet = p_internet, sandbox_browser = p_browser,
           sandbox_app_builds = p_app_builds, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_sandbox_features(boolean, boolean, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_sandbox_features(boolean, boolean, boolean) TO bragnan_app;
