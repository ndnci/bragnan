-- Email accounts (C-001): IMAP and SMTP settings with the sealed password, and the commands the
-- agent received by email (accepted or refused), so a message is never acted on twice.

CREATE TABLE mail_accounts (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    label            text NOT NULL CHECK (length(label) BETWEEN 1 AND 80),
    address          text NOT NULL CHECK (length(address) BETWEEN 3 AND 254),
    display_name     text CHECK (length(display_name) <= 120),
    imap_host        text NOT NULL CHECK (length(imap_host) BETWEEN 1 AND 253),
    imap_port        integer NOT NULL CHECK (imap_port BETWEEN 1 AND 65535),
    imap_security    text NOT NULL CHECK (imap_security IN ('tls', 'starttls', 'none')),
    smtp_host        text NOT NULL CHECK (length(smtp_host) BETWEEN 1 AND 253),
    smtp_port        integer NOT NULL CHECK (smtp_port BETWEEN 1 AND 65535),
    smtp_security    text NOT NULL CHECK (smtp_security IN ('tls', 'starttls', 'none')),
    username         text NOT NULL CHECK (length(username) BETWEEN 1 AND 254),
    -- The password, envelope-encrypted (purpose mail.password; rewrapped with the other secrets).
    key_version      integer NOT NULL,
    wrapped_dek      bytea NOT NULL,
    ciphertext       bytea NOT NULL,
    drafts_folder    text,
    sent_folder      text,
    -- Last connection check: ok, or the error code (auth_failed, unreachable, tls…).
    status           text NOT NULL DEFAULT 'unknown' CHECK (length(status) <= 40),
    checked_at       timestamptz,
    -- Commands by email: off by default. Accepted only from these senders, and only when the
    -- receiving server (authserv_id) authenticated the From domain (DMARC or aligned DKIM).
    commands_enabled boolean NOT NULL DEFAULT false,
    command_senders  text[] NOT NULL DEFAULT '{}' CHECK (cardinality(command_senders) <= 10),
    authserv_id      text CHECK (length(authserv_id) <= 253),
    commands_checked_at timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CHECK (NOT commands_enabled OR (authserv_id IS NOT NULL AND cardinality(command_senders) > 0))
);
CREATE INDEX mail_accounts_user_idx ON mail_accounts (user_id);
CREATE INDEX mail_accounts_commands_idx ON mail_accounts (commands_checked_at NULLS FIRST)
    WHERE commands_enabled;

ALTER TABLE mail_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY mail_accounts_own ON mail_accounts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON mail_accounts TO bragnan_app;

CREATE TABLE mail_commands (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    account_id   uuid NOT NULL REFERENCES mail_accounts(id) ON DELETE CASCADE,
    message_id   text NOT NULL CHECK (length(message_id) BETWEEN 1 AND 300),
    sender       text NOT NULL CHECK (length(sender) <= 254),
    subject      text NOT NULL CHECK (length(subject) <= 300),
    status       text NOT NULL CHECK (status IN ('accepted', 'refused')),
    -- Why it was refused: unknown_sender, no_authentication_results, not_authenticated, too_old,
    -- unreadable.
    reason       text CHECK (length(reason) <= 60),
    run_id       uuid REFERENCES runs(id) ON DELETE SET NULL,
    received_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (account_id, message_id)
);
CREATE INDEX mail_commands_account_idx ON mail_commands (account_id, received_at DESC);

ALTER TABLE mail_commands ENABLE ROW LEVEL SECURITY;
CREATE POLICY mail_commands_own ON mail_commands FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON mail_commands TO bragnan_app;
