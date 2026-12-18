-- The instance's outgoing email, set by an administrator in the app (ADR-0061). One row at most;
-- the password is sealed with the vault keyring. The environment (BRAGNAN_SMTP_*) wins over it.
-- Not visible to the application role; read through the system path only, like `instance_keys`.
CREATE TABLE instance_mail (
    id            uuid PRIMARY KEY,
    single        boolean NOT NULL DEFAULT true UNIQUE CHECK (single),
    -- The nil tenant is a fixed part of the seal, not a reference.
    tenant_id     uuid NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000',
    host          text NOT NULL CHECK (char_length(host) BETWEEN 1 AND 253),
    port          integer NOT NULL CHECK (port BETWEEN 1 AND 65535),
    security      text NOT NULL CHECK (security IN ('tls', 'starttls', 'none')),
    username      text CHECK (char_length(username) BETWEEN 1 AND 254),
    from_address  text NOT NULL CHECK (char_length(from_address) BETWEEN 3 AND 254),
    from_name     text CHECK (char_length(from_name) BETWEEN 1 AND 120),
    key_version   integer,
    wrapped_dek   bytea,
    ciphertext    bytea,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((username IS NULL) = (ciphertext IS NULL)),
    CHECK ((ciphertext IS NULL) = (wrapped_dek IS NULL) AND (ciphertext IS NULL) = (key_version IS NULL))
);
ALTER TABLE instance_mail ENABLE ROW LEVEL SECURITY;

CREATE FUNCTION set_instance_mail(p_id uuid, p_host text, p_port integer, p_security text, p_username text,
                                  p_from_address text, p_from_name text,
                                  p_key_version integer, p_wrapped_dek bytea, p_ciphertext bytea)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can set outgoing email' USING ERRCODE = '42501';
    END IF;
    DELETE FROM instance_mail;
    INSERT INTO instance_mail (id, host, port, security, username, from_address, from_name,
                               key_version, wrapped_dek, ciphertext)
    VALUES (p_id, p_host, p_port, p_security, p_username, p_from_address, p_from_name,
            p_key_version, p_wrapped_dek, p_ciphertext);
END $$;
REVOKE ALL ON FUNCTION set_instance_mail(uuid, text, integer, text, text, text, text, integer, bytea, bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_instance_mail(uuid, text, integer, text, text, text, text, integer, bytea, bytea) TO bragnan_app;

CREATE FUNCTION clear_instance_mail() RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can remove outgoing email' USING ERRCODE = '42501';
    END IF;
    DELETE FROM instance_mail;
END $$;
REVOKE ALL ON FUNCTION clear_instance_mail() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION clear_instance_mail() TO bragnan_app;

-- What happened on each device, chat or address of a delivery, so a test can tell the truth.
ALTER TABLE notification_deliveries
    ADD COLUMN outcomes jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(outcomes) = 'array');

-- A test notification for oneself, sent right away through the given channels: it does not wait for
-- the dispatcher, quiet hours or the digest.
CREATE FUNCTION app_notify_test(p_title text, p_body text, p_channels notification_channel[])
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_id uuid := gen_random_uuid();
BEGIN
    IF app_user() IS NULL THEN
        RAISE EXCEPTION 'no user in scope' USING ERRCODE = '42501';
    END IF;
    INSERT INTO notifications (id, tenant_id, user_id, kind, title, body, subject, priority, dispatched_at)
    VALUES (v_id, app_tenant(), app_user(), 'system.test', p_title, p_body,
            '{"kind": "settings", "id": "notifications"}', 'high', now());
    INSERT INTO notification_deliveries (id, tenant_id, user_id, notification_id, channel)
    SELECT gen_random_uuid(), app_tenant(), app_user(), v_id, c FROM unnest(p_channels) c;
    RETURN v_id;
END $$;
REVOKE ALL ON FUNCTION app_notify_test(text, text, notification_channel[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_notify_test(text, text, notification_channel[]) TO bragnan_app;
