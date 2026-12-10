-- Voice (VO-001, ADR-0031): how each person talks to their assistant. `system` uses the browser's
-- or the device's own speech features; `local` the instance's voice service (no audio leaves the
-- instance); `provider` one of their model providers (billed by that provider, chosen on purpose).
-- Audio itself is never stored.
CREATE TABLE voice_settings (
    user_id        uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    mode           text NOT NULL DEFAULT 'system' CHECK (mode IN ('system', 'local', 'provider')),
    -- Provider mode: which provider, and its models for each direction.
    provider_id    uuid REFERENCES model_providers(id) ON DELETE SET NULL,
    stt_model      text CHECK (char_length(stt_model) BETWEEN 1 AND 200),
    tts_model      text CHECK (char_length(tts_model) BETWEEN 1 AND 200),
    -- The voice's name in the chosen mode (empty: the mode's default, a female voice when there is one).
    voice          text CHECK (char_length(voice) <= 200),
    rate           real NOT NULL DEFAULT 1 CHECK (rate BETWEEN 0.5 AND 2),
    -- Read the assistant's answers aloud; then listen again (continuous conversation, opt-in).
    speak_replies  boolean NOT NULL DEFAULT false,
    conversation   boolean NOT NULL DEFAULT false,
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (NOT conversation OR speak_replies)
);

ALTER TABLE voice_settings ENABLE ROW LEVEL SECURITY;
CREATE POLICY voice_settings_own ON voice_settings FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON voice_settings TO bragnan_app;
