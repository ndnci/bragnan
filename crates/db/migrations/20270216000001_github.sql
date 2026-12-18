-- GitHub (ADR-0078): the instance's GitHub App, made from a manifest by an administrator; each
-- person's connection (a user access token) and the installations it can see; apps drafts pushed to
-- a repository; webhook deliveries already handled.

-- One app per instance. Its client secret, webhook secret and private key are sealed by the vault
-- (purpose "github.app"). Every member reads the public part to connect; administrators write.
CREATE TABLE github_apps (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL UNIQUE REFERENCES tenants(id) ON DELETE CASCADE,
    app_id       bigint NOT NULL UNIQUE CHECK (app_id > 0),
    slug         text NOT NULL CHECK (slug ~ '^[A-Za-z0-9_-]{1,100}$'),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    client_id    text NOT NULL CHECK (client_id ~ '^[A-Za-z0-9._-]{1,100}$'),
    owner_login  text NOT NULL CHECK (owner_login ~ '^[A-Za-z0-9-]{1,39}$'),
    owner_type   text NOT NULL CHECK (char_length(owner_type) BETWEEN 1 AND 40),
    html_url     text NOT NULL CHECK (char_length(html_url) BETWEEN 8 AND 300),
    -- Whether GitHub sends events: only when the public address can receive them.
    webhooks     boolean NOT NULL,
    key_version  integer NOT NULL,
    wrapped_dek  bytea NOT NULL,
    ciphertext   bytea NOT NULL,
    created_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE github_apps ENABLE ROW LEVEL SECURITY;
CREATE POLICY github_apps_read ON github_apps FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant());
CREATE POLICY github_apps_admin ON github_apps FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, DELETE ON github_apps TO bragnan_app;

-- A sign-in or an app registration in progress: single use, bound to the person who started it.
-- Only the hash of `state` is kept; a sign-in's PKCE verifier is sealed ("github.attempt").
CREATE TABLE github_attempts (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind         text NOT NULL CHECK (kind IN ('manifest', 'user')),
    state_hash   bytea NOT NULL UNIQUE,
    context      jsonb NOT NULL DEFAULT '{}',
    key_version  integer,
    wrapped_dek  bytea,
    ciphertext   bytea,
    expires_at   timestamptz NOT NULL,
    consumed_at  timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL))
);

ALTER TABLE github_attempts ENABLE ROW LEVEL SECURITY;
CREATE POLICY github_attempts_own ON github_attempts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON github_attempts TO bragnan_app;

-- A person's connection: their GitHub account and user access token (sealed, "github.tokens").
CREATE TABLE github_accounts (
    id                 uuid PRIMARY KEY,
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id            uuid NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
    app_id             uuid NOT NULL REFERENCES github_apps(id) ON DELETE CASCADE,
    github_user_id     bigint NOT NULL CHECK (github_user_id > 0),
    login              text NOT NULL CHECK (login ~ '^[A-Za-z0-9-]{1,39}$'),
    status             text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'needs_reconnect')),
    key_version        integer NOT NULL,
    wrapped_dek        bytea NOT NULL,
    ciphertext         bytea NOT NULL,
    access_expires_at  timestamptz,
    -- When the installations were last listed with this token.
    synced_at          timestamptz,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE github_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY github_accounts_own ON github_accounts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON github_accounts TO bragnan_app;

-- The installations a person's token can see, with the repositories it reaches in each: events
-- only reach people whose last listing holds the repository.
CREATE TABLE github_installations (
    id                    uuid PRIMARY KEY,
    tenant_id             uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id               uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    account_id            uuid NOT NULL REFERENCES github_accounts(id) ON DELETE CASCADE,
    installation_id       bigint NOT NULL CHECK (installation_id > 0),
    account_login         text NOT NULL CHECK (account_login ~ '^[A-Za-z0-9-]{1,39}$'),
    account_type          text NOT NULL CHECK (char_length(account_type) BETWEEN 1 AND 40),
    repository_selection  text NOT NULL CHECK (repository_selection IN ('all', 'selected')),
    repository_ids        bigint[] NOT NULL DEFAULT '{}' CHECK (cardinality(repository_ids) <= 5000),
    suspended             boolean NOT NULL DEFAULT false,
    synced_at             timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, installation_id)
);
CREATE INDEX github_installations_installation_idx ON github_installations (installation_id);

ALTER TABLE github_installations ENABLE ROW LEVEL SECURITY;
CREATE POLICY github_installations_own ON github_installations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON github_installations TO bragnan_app;

-- An app draft stored on GitHub: each new revision becomes one commit on the branch.
CREATE TABLE github_draft_links (
    draft_id          uuid PRIMARY KEY REFERENCES app_drafts(id) ON DELETE CASCADE,
    tenant_id         uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id           uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    repository        text NOT NULL CHECK (repository ~ '^[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}$'),
    repository_id     bigint NOT NULL CHECK (repository_id > 0),
    branch            text NOT NULL CHECK (char_length(branch) BETWEEN 1 AND 200),
    -- The draft revision and the commit of the last push.
    pushed_revision   integer,
    pushed_sha        text CHECK (pushed_sha ~ '^[0-9a-f]{40,64}$'),
    -- ok, diverged (the branch moved on GitHub), or failed (a stable code in `error`).
    state             text NOT NULL DEFAULT 'ok' CHECK (state IN ('ok', 'diverged', 'failed')),
    error             text CHECK (char_length(error) <= 40),
    attempts          integer NOT NULL DEFAULT 0,
    -- The revision the last failed attempt was for: a new revision is tried without waiting.
    attempted_revision integer,
    next_attempt_at   timestamptz,
    pushed_at         timestamptz,
    created_at        timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE github_draft_links ENABLE ROW LEVEL SECURITY;
CREATE POLICY github_draft_links_own ON github_draft_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM app_drafts d WHERE d.id = draft_id AND d.user_id = app_user()));
GRANT SELECT, INSERT, UPDATE, DELETE ON github_draft_links TO bragnan_app;

-- Deliveries already handled (GitHub's `X-GitHub-Delivery`), kept three days. System path only.
CREATE TABLE github_deliveries (
    delivery_id  text PRIMARY KEY CHECK (char_length(delivery_id) BETWEEN 1 AND 100),
    received_at  timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE github_deliveries ENABLE ROW LEVEL SECURITY;

-- GitHub's notifications have a subject of their own in the inbox (ADR-0068): a person may take
-- them as a daily digest, or keep them silent, apart from the rest.
ALTER TABLE subjects DROP CONSTRAINT subjects_key_check;
ALTER TABLE subjects ADD CONSTRAINT subjects_key_check
    CHECK (key ~ '^(approvals|reminders|tasks|people|files|apps|github|system|general|automation:[0-9a-f-]{36})$');

CREATE OR REPLACE FUNCTION subject_key(p_kind text, p_subject jsonb) RETURNS text LANGUAGE sql IMMUTABLE AS $$
SELECT CASE
    WHEN p_kind LIKE 'approval.%' OR p_kind = 'automation.approval' THEN 'approvals'
    WHEN p_kind LIKE 'reminder.%' OR p_kind = 'task.reminder' THEN 'reminders'
    WHEN p_subject->>'kind' = 'automation'
         AND coalesce(p_subject->>'id', '') ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
        THEN 'automation:' || (p_subject->>'id')
    WHEN p_kind LIKE 'task.%' THEN 'tasks'
    WHEN p_kind LIKE 'person.%' THEN 'people'
    WHEN p_kind LIKE 'file.%' THEN 'files'
    WHEN p_kind LIKE 'app.%' THEN 'apps'
    WHEN p_kind LIKE 'github.%' THEN 'github'
    WHEN p_kind LIKE 'instance.%' OR p_kind LIKE 'registry.%' THEN 'system'
    ELSE 'general'
END $$;
