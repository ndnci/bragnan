-- Settings of the instance an administrator chose in the app (ADR-0083), one row per value. Secrets
-- are sealed with the vault keyring. The environment wins over what is here.
-- Not visible to the application role; read through the system path only, like `instance_mail`.
CREATE TABLE instance_options (
    id            uuid PRIMARY KEY,
    -- The nil tenant is a fixed part of the seal, not a reference.
    tenant_id     uuid NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000',
    -- What is set together (a service, a limit), and the value's name in it.
    unit          text NOT NULL CHECK (char_length(unit) BETWEEN 1 AND 60),
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    value         text CHECK (char_length(value) BETWEEN 1 AND 16384),
    key_version   integer,
    wrapped_dek   bytea,
    ciphertext    bytea,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (unit, name),
    CHECK ((value IS NULL) <> (ciphertext IS NULL)),
    CHECK ((ciphertext IS NULL) = (wrapped_dek IS NULL) AND (ciphertext IS NULL) = (key_version IS NULL))
);
ALTER TABLE instance_options ENABLE ROW LEVEL SECURITY;

-- Replaces every value of a unit (none: back to the default), and tells the API and the workers,
-- which take it up at once.
CREATE FUNCTION set_instance_options(p_unit text, p_ids uuid[], p_names text[], p_values text[],
                                     p_key_versions integer[], p_wrapped_keys bytea[], p_ciphertexts bytea[])
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change instance settings' USING ERRCODE = '42501';
    END IF;
    DELETE FROM instance_options WHERE unit = p_unit;
    INSERT INTO instance_options (id, unit, name, value, key_version, wrapped_dek, ciphertext)
    SELECT v.id, p_unit, v.name, v.value, v.key_version, v.wrapped_dek, v.ciphertext
      FROM unnest(p_ids, p_names, p_values, p_key_versions, p_wrapped_keys, p_ciphertexts)
           AS v(id, name, value, key_version, wrapped_dek, ciphertext);
    PERFORM pg_notify('bragnan_settings', p_unit);
END $$;
REVOKE ALL ON FUNCTION set_instance_options(text, uuid[], text[], text[], integer[], bytea[], bytea[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_instance_options(text, uuid[], text[], text[], integer[], bytea[], bytea[]) TO bragnan_app;
