-- The sites programs and the browser may reach, chosen by an instance administrator (ADR-0045):
-- a narrowing of what the sandbox's controller allows (BRAGNAN_SANDBOX_EGRESS_ALLOW), never more.
-- NULL: everything the controller allows.
ALTER TABLE instance_settings ADD COLUMN sandbox_sites text[];

CREATE FUNCTION set_sandbox_sites(p_sites text[])
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change the code sandbox' USING ERRCODE = '42501';
    END IF;
    IF p_sites IS NOT NULL AND cardinality(p_sites) > 100 THEN
        RAISE EXCEPTION 'at most 100 sites' USING ERRCODE = '22023';
    END IF;
    UPDATE instance_settings SET sandbox_sites = p_sites, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_sandbox_sites(text[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_sandbox_sites(text[]) TO bragnan_app;
