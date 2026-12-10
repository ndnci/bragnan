-- Mobile app notifications (MO-001, ADR-0033): the Expo push token of each paired phone, tied to
-- its device session so that signing the device out stops its notifications. Pushes carry no
-- content (a generic line and identifiers); the app fetches the notification from the instance.
CREATE TABLE mobile_push_tokens (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    session_id       uuid NOT NULL UNIQUE REFERENCES sessions(id) ON DELETE CASCADE,
    token            text NOT NULL UNIQUE
                     CHECK (token ~ '^Expo(nent)?PushToken\[[A-Za-z0-9_-]{10,200}\]$'),
    platform         text NOT NULL CHECK (platform IN ('ios', 'android')),
    label            text CHECK (label IS NULL OR char_length(label) <= 120),
    failures         integer NOT NULL DEFAULT 0,
    created_at       timestamptz NOT NULL DEFAULT now(),
    last_success_at  timestamptz
);
CREATE INDEX mobile_push_tokens_user_idx ON mobile_push_tokens (user_id);

ALTER TABLE mobile_push_tokens ENABLE ROW LEVEL SECURITY;
CREATE POLICY mobile_push_tokens_owner ON mobile_push_tokens FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, DELETE ON mobile_push_tokens TO bragnan_app;

-- A phone's token belongs to the device session that registered it last: when another person
-- pairs the same phone, the previous person's registration is removed so their notifications
-- never reach it. A session has at most one token.
CREATE FUNCTION app_mobile_push_register(p_session uuid, p_token text, p_platform text, p_label text)
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_id uuid;
BEGIN
    IF app_user() IS NULL OR NOT EXISTS (
        SELECT 1 FROM sessions
        WHERE id = p_session AND user_id = app_user() AND tenant_id = app_tenant()
          AND kind = 'mobile' AND revoked_at IS NULL AND expires_at > now()
    ) THEN
        RAISE EXCEPTION 'not a mobile session of this user' USING ERRCODE = '42501';
    END IF;
    DELETE FROM mobile_push_tokens WHERE (token = p_token OR session_id = p_session);
    INSERT INTO mobile_push_tokens (id, tenant_id, user_id, session_id, token, platform, label)
    VALUES (gen_random_uuid(), app_tenant(), app_user(), p_session, p_token, p_platform, p_label)
    RETURNING id INTO v_id;
    RETURN v_id;
END $$;
REVOKE ALL ON FUNCTION app_mobile_push_register(uuid, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_mobile_push_register(uuid, text, text, text) TO bragnan_app;
