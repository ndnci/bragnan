-- Identity, workspaces, sessions, audit and durable job queue.
-- Runs as bragnan_owner. Request transactions run as bragnan_app (SET LOCAL ROLE), see ADR-0003.

-- ---------------------------------------------------------------------------------------------
-- Request identity helpers (values set per transaction with set_config(..., true)).
-- Missing settings yield NULL, which makes every policy deny.
-- ---------------------------------------------------------------------------------------------
CREATE FUNCTION app_tenant() RETURNS uuid LANGUAGE sql STABLE AS
$$ SELECT nullif(current_setting('app.tenant_id', true), '')::uuid $$;

CREATE FUNCTION app_user() RETURNS uuid LANGUAGE sql STABLE AS
$$ SELECT nullif(current_setting('app.user_id', true), '')::uuid $$;

CREATE TYPE workspace_kind AS ENUM ('personal', 'family', 'team');
CREATE TYPE member_role AS ENUM ('owner', 'admin', 'member', 'viewer');
CREATE TYPE session_kind AS ENUM ('web', 'mobile', 'extension', 'cli');

CREATE TABLE tenants (
    id          uuid PRIMARY KEY,
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
    id                  uuid PRIMARY KEY,
    tenant_id           uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    email               citext NOT NULL UNIQUE CHECK (length(email) BETWEEN 3 AND 320),
    display_name        text NOT NULL CHECK (length(display_name) BETWEEN 1 AND 120),
    locale              text NOT NULL DEFAULT 'en' CHECK (locale IN ('en', 'fr', 'it', 'es', 'de')),
    theme               text NOT NULL DEFAULT 'system' CHECK (theme IN ('system', 'light', 'dark')),
    timezone            text NOT NULL DEFAULT 'UTC',
    password_hash       text,
    totp_secret_enc     bytea,
    totp_enabled_at     timestamptz,
    is_instance_admin   boolean NOT NULL DEFAULT false,
    disabled_at         timestamptz,
    onboarding_done_at  timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX users_tenant_idx ON users (tenant_id);

CREATE TABLE workspaces (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    kind            workspace_kind NOT NULL,
    name            text NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    created_by      uuid REFERENCES users(id) ON DELETE SET NULL,
    -- Whether agents of members may talk to each other inside this workspace (opt-in, capability-scoped).
    agent_to_agent  boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id)
);
-- Exactly one personal workspace per user.
CREATE UNIQUE INDEX workspaces_one_personal_per_user ON workspaces (created_by) WHERE kind = 'personal';

CREATE TABLE memberships (
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role          member_role NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, user_id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX memberships_user_idx ON memberships (user_id);

-- Workspaces the current user belongs to. SECURITY DEFINER avoids recursive RLS on memberships.
CREATE FUNCTION app_workspaces() RETURNS uuid[] LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public AS
$$ SELECT coalesce(array_agg(workspace_id), '{}') FROM memberships
   WHERE user_id = app_user() AND tenant_id = app_tenant() $$;

CREATE FUNCTION app_workspace_role(ws uuid) RETURNS member_role LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public AS
$$ SELECT role FROM memberships WHERE workspace_id = ws AND user_id = app_user() AND tenant_id = app_tenant() $$;

-- Each user's personal agent (named by the user).
CREATE TABLE agents (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    owner_user_id  uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name           text NOT NULL CHECK (length(name) BETWEEN 1 AND 60),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX agents_one_per_owner ON agents (owner_user_id);

CREATE TABLE sessions (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash    bytea NOT NULL UNIQUE,
    kind          session_kind NOT NULL,
    device_name   text,
    user_agent    text,
    ip            inet,
    mfa_verified  boolean NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_seen_at  timestamptz NOT NULL DEFAULT now(),
    expires_at    timestamptz NOT NULL,
    revoked_at    timestamptz
);
CREATE INDEX sessions_user_idx ON sessions (user_id) WHERE revoked_at IS NULL;

-- One-time, expiring bootstrap tokens for the first administrator (instance-global, owner-only access).
CREATE TABLE bootstrap_tokens (
    id          uuid PRIMARY KEY,
    token_hash  bytea NOT NULL UNIQUE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL,
    used_at     timestamptz
);

-- Audit log: separate from operational logs, metadata is redacted before insert.
CREATE TABLE audit_log (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id    uuid REFERENCES tenants(id) ON DELETE CASCADE,
    actor_type   text NOT NULL CHECK (actor_type IN ('user', 'agent', 'system', 'anonymous', 'plugin')),
    actor_id     uuid,
    action       text NOT NULL,
    target_type  text,
    target_id    text,
    outcome      text NOT NULL CHECK (outcome IN ('success', 'failure', 'denied')),
    ip           inet,
    request_id   text,
    metadata     jsonb NOT NULL DEFAULT '{}',
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX audit_log_tenant_time_idx ON audit_log (tenant_id, created_at DESC);

-- ---------------------------------------------------------------------------------------------
-- Durable job queue (ADR-0002). Accessed by the queue crate; workers use the owner role (system path),
-- request handlers may only enqueue jobs for their own tenant.
-- ---------------------------------------------------------------------------------------------
CREATE TYPE job_status AS ENUM ('queued', 'running', 'succeeded', 'dead', 'cancelled');

CREATE TABLE jobs (
    id                uuid PRIMARY KEY,
    tenant_id         uuid REFERENCES tenants(id) ON DELETE CASCADE,
    queue             text NOT NULL,
    kind              text NOT NULL,
    payload           jsonb NOT NULL DEFAULT '{}',
    priority          smallint NOT NULL DEFAULT 0,
    status            job_status NOT NULL DEFAULT 'queued',
    attempts          integer NOT NULL DEFAULT 0,
    max_attempts      integer NOT NULL DEFAULT 5 CHECK (max_attempts BETWEEN 1 AND 100),
    run_at            timestamptz NOT NULL DEFAULT now(),
    locked_by         text,
    lease_expires_at  timestamptz,
    last_error        text,
    idempotency_key   text,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    finished_at       timestamptz
);
CREATE INDEX jobs_ready_idx ON jobs (queue, priority DESC, run_at) WHERE status = 'queued';
CREATE INDEX jobs_lease_idx ON jobs (lease_expires_at) WHERE status = 'running';
CREATE UNIQUE INDEX jobs_idempotency_idx
    ON jobs (coalesce(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid), queue, idempotency_key)
    WHERE idempotency_key IS NOT NULL;

-- ---------------------------------------------------------------------------------------------
-- Row-Level Security
-- ---------------------------------------------------------------------------------------------
ALTER TABLE tenants ENABLE ROW LEVEL SECURITY;
ALTER TABLE users ENABLE ROW LEVEL SECURITY;
ALTER TABLE workspaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE memberships ENABLE ROW LEVEL SECURITY;
ALTER TABLE agents ENABLE ROW LEVEL SECURITY;
ALTER TABLE sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE bootstrap_tokens ENABLE ROW LEVEL SECURITY; -- no policy for bragnan_app: owner only

CREATE POLICY tenants_self ON tenants FOR SELECT TO bragnan_app USING (id = app_tenant());

-- Users see themselves and co-members of their workspaces (same tenant); they update only themselves.
CREATE POLICY users_read ON users FOR SELECT TO bragnan_app USING (
    tenant_id = app_tenant() AND (
        id = app_user()
        OR id IN (SELECT m.user_id FROM memberships m WHERE m.workspace_id = ANY (app_workspaces()))
    )
);
CREATE POLICY users_update_self ON users FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND id = app_user());

CREATE POLICY workspaces_member ON workspaces FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND id = ANY (app_workspaces()));
CREATE POLICY workspaces_insert ON workspaces FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND created_by = app_user() AND kind <> 'personal');
CREATE POLICY workspaces_admin_update ON workspaces FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_workspace_role(id) IN ('owner', 'admin'));
CREATE POLICY workspaces_owner_delete ON workspaces FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND kind <> 'personal' AND app_workspace_role(id) = 'owner');

CREATE POLICY memberships_read ON memberships FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR workspace_id = ANY (app_workspaces())));
CREATE POLICY memberships_admin_write ON memberships FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_workspace_role(workspace_id) IN ('owner', 'admin'))
    WITH CHECK (tenant_id = app_tenant() AND app_workspace_role(workspace_id) IN ('owner', 'admin'));

CREATE POLICY agents_owner ON agents FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND owner_user_id = app_user());

CREATE POLICY sessions_owner ON sessions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

-- Users read audit entries about their own actions; inserts must target their own tenant.
CREATE POLICY audit_read_own ON audit_log FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND actor_id = app_user());
CREATE POLICY audit_insert ON audit_log FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant());

CREATE POLICY jobs_enqueue ON jobs FOR INSERT TO bragnan_app WITH CHECK (tenant_id = app_tenant());

GRANT USAGE ON SCHEMA public TO bragnan_app;
GRANT SELECT ON tenants TO bragnan_app;
GRANT SELECT, UPDATE ON users TO bragnan_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON workspaces, memberships, agents TO bragnan_app;
GRANT SELECT, INSERT, UPDATE ON sessions TO bragnan_app;
GRANT SELECT, INSERT ON audit_log TO bragnan_app;
GRANT INSERT ON jobs TO bragnan_app;
GRANT EXECUTE ON FUNCTION app_tenant(), app_user(), app_workspaces(), app_workspace_role(uuid) TO bragnan_app;
