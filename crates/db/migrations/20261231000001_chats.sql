-- Chat apps (C-002): a person links their Telegram or WhatsApp chat with a one-time code, then
-- talks to their assistant there, answers its approvals and receives notifications.

CREATE TABLE chat_links (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    channel         text NOT NULL CHECK (channel IN ('telegram', 'whatsapp')),
    -- Telegram chat id, or the WhatsApp number (digits).
    external_id     text NOT NULL CHECK (length(external_id) BETWEEN 1 AND 64),
    display_name    text NOT NULL DEFAULT '' CHECK (length(display_name) <= 120),
    -- Approval requests of runs started here come with Allow / Deny buttons.
    approvals       boolean NOT NULL DEFAULT true,
    -- WhatsApp only allows free-form messages within 24 hours of the person's last message.
    last_inbound_at timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (channel, external_id),
    UNIQUE (user_id, channel)
);

ALTER TABLE chat_links ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_links_own ON chat_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_links TO bragnan_app;

-- One-time link codes; only a hash is kept.
CREATE TABLE chat_link_codes (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    channel     text NOT NULL CHECK (channel IN ('telegram', 'whatsapp')),
    code_hash   bytea NOT NULL UNIQUE,
    expires_at  timestamptz NOT NULL,
    used_at     timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX chat_link_codes_user_idx ON chat_link_codes (user_id);

ALTER TABLE chat_link_codes ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_link_codes_own ON chat_link_codes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_link_codes TO bragnan_app;

-- Updates already handled (Telegram update ids, WhatsApp message ids): a retried webhook or a
-- repeated poll never acts twice. System path only (written before anyone is known).
CREATE TABLE chat_updates (
    channel     text NOT NULL,
    update_id   text NOT NULL CHECK (length(update_id) <= 200),
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (channel, update_id)
);
ALTER TABLE chat_updates ENABLE ROW LEVEL SECURITY;

-- Runs started from a chat: the answer goes back there when the run ends.
CREATE TABLE chat_runs (
    run_id      uuid PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    link_id     uuid NOT NULL REFERENCES chat_links(id) ON DELETE CASCADE,
    replied_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX chat_runs_pending_idx ON chat_runs (created_at) WHERE replied_at IS NULL;

ALTER TABLE chat_runs ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_runs_own ON chat_runs FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_runs TO bragnan_app;

-- Approval requests sent to a chat with buttons (each one once).
CREATE TABLE chat_prompts (
    approval_id uuid PRIMARY KEY REFERENCES approvals(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    link_id     uuid NOT NULL REFERENCES chat_links(id) ON DELETE CASCADE,
    -- The chat message carrying the buttons, to take them away once answered.
    message_ref text CHECK (length(message_ref) <= 200),
    sent_at     timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE chat_prompts ENABLE ROW LEVEL SECURITY;
CREATE POLICY chat_prompts_own ON chat_prompts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON chat_prompts TO bragnan_app;

-- Notifications can go to linked chats.
ALTER TYPE notification_channel ADD VALUE 'chat';
ALTER TABLE notification_settings ADD COLUMN chat_enabled boolean NOT NULL DEFAULT true;
