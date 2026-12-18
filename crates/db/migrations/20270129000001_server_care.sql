-- Looking after the server from the interface (ADR-0063).

-- Administrators can stop the update checks, which published images make on their own.
ALTER TABLE update_status ADD COLUMN checks_on boolean NOT NULL DEFAULT true;

-- Backups are made by scripts outside the server (install.sh, the all-in-one image, make backup);
-- each one writes a line here, as the database's superuser, so that Health can tell how old the
-- last one is. System table: no tenant data; administrators see it through the API.
CREATE TABLE backup_runs (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at         timestamptz NOT NULL DEFAULT now(),
    ok         boolean NOT NULL,
    bytes      bigint NOT NULL DEFAULT 0,
    -- Encrypted backups hold the vault's master key; plain ones do not.
    encrypted  boolean NOT NULL DEFAULT false
);
CREATE INDEX backup_runs_at_idx ON backup_runs (at DESC);

ALTER TABLE instance_settings
    -- Back up every night, through the manager.
    ADD COLUMN backups_nightly  boolean NOT NULL DEFAULT false,
    -- The host backs this instance up with its own tools: Health does not ask for backups.
    ADD COLUMN backups_by_host  boolean NOT NULL DEFAULT false,
    -- The ClamAV server an administrator gave (host:port); NULL: the environment's, if any.
    ADD COLUMN clamav_addr      text CHECK (length(clamav_addr) BETWEEN 3 AND 260);

CREATE FUNCTION set_update_checks(p_on boolean)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can turn update checks on or off' USING ERRCODE = '42501';
    END IF;
    UPDATE update_status SET checks_on = p_on;
END $$;

CREATE FUNCTION set_backup_settings(p_nightly boolean, p_by_host boolean)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change the backups' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET backups_nightly = p_nightly, backups_by_host = p_by_host, updated_at = now();
END $$;

CREATE FUNCTION set_clamav_addr(p_addr text)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can choose the antivirus' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET clamav_addr = p_addr, updated_at = now();
END $$;

REVOKE ALL ON FUNCTION set_update_checks(boolean), set_backup_settings(boolean, boolean), set_clamav_addr(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_update_checks(boolean), set_backup_settings(boolean, boolean), set_clamav_addr(text) TO bragnan_app;
