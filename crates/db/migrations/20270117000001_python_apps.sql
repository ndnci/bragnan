-- Apps written in Python (ADR-0049): an instance administrator turns them on, then the worker
-- downloads the pinned Python runtime into the apps folder; turning them off deletes it.
ALTER TABLE instance_settings ADD COLUMN python_apps boolean NOT NULL DEFAULT false;

-- What the worker last did with the runtime. System table: no tenant data; administrators read it
-- through the API.
CREATE TABLE python_runtime_status (
    singleton   boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    -- off, downloading, ready or failed.
    state       text NOT NULL DEFAULT 'off' CHECK (state IN ('off', 'downloading', 'ready', 'failed')),
    -- Why the last download failed; NULL otherwise.
    error       text,
    changed_at  timestamptz NOT NULL DEFAULT now()
);
INSERT INTO python_runtime_status DEFAULT VALUES;

CREATE FUNCTION set_python_apps(p_on boolean)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can turn Python apps on or off' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET python_apps = p_on, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_python_apps(boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_python_apps(boolean) TO bragnan_app;
