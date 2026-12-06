-- Device pairing (B-013): a signed-in person creates a one-time pairing code (shown as a QR code);
-- the device trades it, once, for its own session. Only the code's SHA-256 is stored.

CREATE TABLE device_pairings (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash    bytea NOT NULL UNIQUE CHECK (length(code_hash) = 32),
    kind         session_kind NOT NULL CHECK (kind <> 'web'),
    label        text CHECK (char_length(label) <= 120),
    expires_at   timestamptz NOT NULL,
    consumed_at  timestamptz,
    session_id   uuid REFERENCES sessions(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX device_pairings_user_idx ON device_pairings (user_id, created_at DESC);

ALTER TABLE device_pairings ENABLE ROW LEVEL SECURITY;
CREATE POLICY device_pairings_own ON device_pairings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON device_pairings TO bragnan_app;
