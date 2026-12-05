-- Notification channels (T-003): per-user settings, quiet hours, digest, Web Push subscriptions,
-- one delivery row per notification and channel, and instance keys (VAPID) sealed by the vault.
-- The inbox (`notifications`) stays the record: channels only deliver copies of it.

CREATE TYPE notification_channel AS ENUM ('email', 'push');
-- pending: waiting to be sent (possibly after quiet hours); digest: waiting for the daily digest;
-- sent / failed / skipped are final. `reason` says why a delivery was skipped or failed.
CREATE TYPE delivery_status AS ENUM ('pending', 'digest', 'sent', 'failed', 'skipped');

CREATE TABLE notification_settings (
    user_id             uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id           uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    email_enabled       boolean NOT NULL DEFAULT false,
    push_enabled        boolean NOT NULL DEFAULT true,
    -- Per kind and channel: {"task.reminder": {"email": false}}. A missing entry means "on".
    kinds               jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(kinds) = 'object'),
    -- Quiet hours in minutes after local midnight (profile time zone); may wrap past midnight.
    quiet_start         smallint CHECK (quiet_start BETWEEN 0 AND 1439),
    quiet_end           smallint CHECK (quiet_end BETWEEN 0 AND 1439),
    quiet_allow_urgent  boolean NOT NULL DEFAULT true,
    digest_enabled      boolean NOT NULL DEFAULT false,
    digest_hour         smallint NOT NULL DEFAULT 8 CHECK (digest_hour BETWEEN 0 AND 23),
    last_digest_at      timestamptz,
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CHECK ((quiet_start IS NULL) = (quiet_end IS NULL)),
    CHECK (quiet_start IS NULL OR quiet_start <> quiet_end)
);

CREATE TABLE push_subscriptions (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    endpoint         text NOT NULL CHECK (char_length(endpoint) BETWEEN 10 AND 1000),
    -- Browser keys (RFC 8291): uncompressed P-256 point and 16-byte authentication secret.
    p256dh           bytea NOT NULL CHECK (length(p256dh) = 65),
    auth             bytea NOT NULL CHECK (length(auth) = 16),
    label            text CHECK (label IS NULL OR char_length(label) <= 120),
    failures         integer NOT NULL DEFAULT 0,
    created_at       timestamptz NOT NULL DEFAULT now(),
    last_success_at  timestamptz,
    UNIQUE (endpoint)
);
CREATE INDEX push_subscriptions_user_idx ON push_subscriptions (user_id);

ALTER TABLE notifications ADD COLUMN dispatched_at timestamptz;
-- Notifications created before channels existed are not sent again.
UPDATE notifications SET dispatched_at = created_at;
CREATE INDEX notifications_dispatch_idx ON notifications (created_at) WHERE dispatched_at IS NULL;

CREATE TABLE notification_deliveries (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    notification_id  uuid NOT NULL REFERENCES notifications(id) ON DELETE CASCADE,
    channel          notification_channel NOT NULL,
    status           delivery_status NOT NULL DEFAULT 'pending',
    reason           text CHECK (reason IS NULL OR char_length(reason) <= 60),
    attempts         integer NOT NULL DEFAULT 0,
    next_attempt_at  timestamptz NOT NULL DEFAULT now(),
    lease_until      timestamptz,
    sent_at          timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (notification_id, channel)
);
CREATE INDEX notification_deliveries_due_idx ON notification_deliveries (next_attempt_at) WHERE status = 'pending';
CREATE INDEX notification_deliveries_digest_idx ON notification_deliveries (user_id) WHERE status = 'digest';
CREATE INDEX notification_deliveries_recent_idx ON notification_deliveries (user_id, channel, sent_at) WHERE status = 'sent';

-- Instance-wide keys (e.g. the VAPID key pair for Web Push), sealed with the vault keyring.
-- Not visible to the application role; read through the system path only. The nil tenant is a
-- fixed AAD component, not a reference.
CREATE TABLE instance_keys (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000',
    name         text NOT NULL UNIQUE CHECK (char_length(name) BETWEEN 1 AND 60),
    public       bytea,
    key_version  integer NOT NULL,
    wrapped_dek  bytea NOT NULL,
    ciphertext   bytea NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE instance_keys ENABLE ROW LEVEL SECURITY;

-- A browser endpoint belongs to whoever subscribed last: when someone else signs in on the same
-- browser and turns notifications on, the previous person's subscription is removed so their
-- notifications never reach this device.
CREATE FUNCTION app_push_subscribe(p_endpoint text, p_p256dh bytea, p_auth bytea, p_label text)
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_id uuid;
BEGIN
    IF app_user() IS NULL THEN
        RAISE EXCEPTION 'no user' USING ERRCODE = '42501';
    END IF;
    DELETE FROM push_subscriptions WHERE endpoint = p_endpoint AND user_id <> app_user();
    INSERT INTO push_subscriptions (id, tenant_id, user_id, endpoint, p256dh, auth, label)
    VALUES (gen_random_uuid(), app_tenant(), app_user(), p_endpoint, p_p256dh, p_auth, p_label)
    ON CONFLICT (endpoint) DO UPDATE
        SET p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth, label = EXCLUDED.label, failures = 0
    RETURNING id INTO v_id;
    RETURN v_id;
END $$;
REVOKE ALL ON FUNCTION app_push_subscribe(text, bytea, bytea, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_push_subscribe(text, bytea, bytea, text) TO bragnan_app;

ALTER TABLE notification_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE push_subscriptions ENABLE ROW LEVEL SECURITY;
ALTER TABLE notification_deliveries ENABLE ROW LEVEL SECURITY;

CREATE POLICY notification_settings_owner ON notification_settings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY push_subscriptions_owner ON push_subscriptions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY notification_deliveries_owner ON notification_deliveries FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());

GRANT SELECT, INSERT, UPDATE ON notification_settings TO bragnan_app;
GRANT SELECT, DELETE ON push_subscriptions TO bragnan_app;
GRANT UPDATE (label) ON push_subscriptions TO bragnan_app;
GRANT SELECT ON notification_deliveries TO bragnan_app;
