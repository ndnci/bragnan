-- Conversations, messages and the run/step/event protocol (ADR-0005).

CREATE TABLE conversations (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    agent_id       uuid NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    title          text CHECK (title IS NULL OR char_length(title) <= 200),
    archived_at    timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX conversations_user_idx ON conversations (tenant_id, user_id, updated_at DESC);

CREATE TYPE message_role AS ENUM ('user', 'agent', 'system');

CREATE TABLE messages (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    conversation_id  uuid NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role             message_role NOT NULL,
    content          text NOT NULL CHECK (char_length(content) <= 100000),
    run_id           uuid,
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX messages_conversation_idx ON messages (conversation_id, created_at);

CREATE TYPE run_status AS ENUM (
    'queued', 'running', 'waiting_user', 'paused', 'succeeded', 'failed', 'cancelled'
);

CREATE TABLE runs (
    id                uuid PRIMARY KEY,
    tenant_id         uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id      uuid NOT NULL,
    user_id           uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    agent_id          uuid NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    conversation_id   uuid NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    input_message_id  uuid REFERENCES messages(id) ON DELETE SET NULL,
    trigger           text NOT NULL DEFAULT 'user' CHECK (trigger IN ('user', 'automation', 'channel', 'system')),
    status            run_status NOT NULL DEFAULT 'queued',
    -- Last appended event sequence; incremented under the row lock so seq is gapless per run.
    last_seq          bigint NOT NULL DEFAULT 0,
    cancel_requested  boolean NOT NULL DEFAULT false,
    model             text,
    tokens_in         bigint NOT NULL DEFAULT 0,
    tokens_out        bigint NOT NULL DEFAULT 0,
    cost_micros       bigint NOT NULL DEFAULT 0,
    error_code        text,
    error_message     text,
    created_at        timestamptz NOT NULL DEFAULT now(),
    started_at        timestamptz,
    finished_at       timestamptz,
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX runs_user_idx ON runs (tenant_id, user_id, created_at DESC);
CREATE INDEX runs_conversation_idx ON runs (conversation_id, created_at);
ALTER TABLE messages ADD CONSTRAINT messages_run_fk FOREIGN KEY (run_id) REFERENCES runs(id) ON DELETE SET NULL;

CREATE TYPE step_status AS ENUM (
    'pending', 'running', 'waiting_user', 'paused', 'succeeded', 'failed', 'cancelled', 'uncertain'
);

CREATE TABLE run_steps (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    run_id           uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    parent_step_id   uuid REFERENCES run_steps(id) ON DELETE CASCADE,
    kind             text NOT NULL CHECK (kind IN ('interpret', 'context', 'plan', 'model', 'tool', 'approval', 'delegate', 'verify', 'respond')),
    status           step_status NOT NULL DEFAULT 'pending',
    title            text NOT NULL CHECK (char_length(title) <= 300),
    public_summary   text CHECK (public_summary IS NULL OR char_length(public_summary) <= 4000),
    tool             text,
    model            text,
    tokens_in        bigint NOT NULL DEFAULT 0,
    tokens_out       bigint NOT NULL DEFAULT 0,
    cost_micros      bigint NOT NULL DEFAULT 0,
    idempotency_key  text,
    started_at       timestamptz,
    finished_at      timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX run_steps_run_idx ON run_steps (run_id, created_at);

-- Append-only event log. Payloads are redacted, public data only (never chain-of-thought or secrets).
CREATE TABLE run_events (
    run_id      uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    seq         bigint NOT NULL CHECK (seq > 0),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    step_id     uuid REFERENCES run_steps(id) ON DELETE CASCADE,
    type        text NOT NULL,
    payload     jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, seq)
);

-- Subscribers are woken after commit (payload "run_id:seq"); they then read from the table, so a
-- missed notification only delays delivery until the next poll, it never loses an event.
CREATE FUNCTION notify_run_event() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('bragnan_run_events', NEW.run_id::text || ':' || NEW.seq::text);
    RETURN NULL;
END $$;
CREATE TRIGGER run_events_notify AFTER INSERT ON run_events FOR EACH ROW EXECUTE FUNCTION notify_run_event();

-- Events are immutable.
CREATE FUNCTION forbid_event_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'run_events is append-only' USING ERRCODE = '42501';
END $$;
CREATE TRIGGER run_events_immutable BEFORE UPDATE ON run_events FOR EACH ROW EXECUTE FUNCTION forbid_event_mutation();

ALTER TABLE conversations ENABLE ROW LEVEL SECURITY;
ALTER TABLE messages ENABLE ROW LEVEL SECURITY;
ALTER TABLE runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE run_steps ENABLE ROW LEVEL SECURITY;
ALTER TABLE run_events ENABLE ROW LEVEL SECURITY;

CREATE POLICY conversations_owner ON conversations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY messages_owner ON messages FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY runs_owner ON runs FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY run_steps_owner ON run_steps FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
CREATE POLICY run_events_read ON run_events FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
CREATE POLICY run_events_append ON run_events FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));

GRANT SELECT, INSERT, UPDATE, DELETE ON conversations, messages TO bragnan_app;
GRANT SELECT, INSERT, UPDATE ON runs, run_steps TO bragnan_app;
GRANT SELECT, INSERT ON run_events TO bragnan_app;

-- Scoped transactions (e.g. run creation) enqueue jobs through this function: it inserts only for the
-- caller's own tenant and never exposes job rows, so bragnan_app needs no SELECT on jobs (which
-- `ON CONFLICT` on the idempotency index would otherwise require).
CREATE FUNCTION enqueue_job(
    p_id uuid, p_tenant uuid, p_queue text, p_kind text, p_payload jsonb, p_priority smallint,
    p_max_attempts integer, p_run_at timestamptz, p_idempotency_key text
) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    scoped_tenant text := current_setting('app.tenant_id', true);
    inserted integer;
BEGIN
    IF coalesce(scoped_tenant, '') <> '' AND p_tenant IS DISTINCT FROM scoped_tenant::uuid THEN
        RAISE EXCEPTION 'cannot enqueue a job for another tenant' USING ERRCODE = '42501';
    END IF;
    INSERT INTO jobs (id, tenant_id, queue, kind, payload, priority, max_attempts, run_at, idempotency_key)
    VALUES (p_id, p_tenant, p_queue, p_kind, p_payload, p_priority, p_max_attempts, coalesce(p_run_at, now()), p_idempotency_key)
    ON CONFLICT (coalesce(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid), queue, idempotency_key)
        WHERE idempotency_key IS NOT NULL DO NOTHING;
    GET DIAGNOSTICS inserted = ROW_COUNT;
    RETURN inserted = 1;
END $$;
REVOKE ALL ON FUNCTION enqueue_job(uuid, uuid, text, text, jsonb, smallint, integer, timestamptz, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION enqueue_job(uuid, uuid, text, text, jsonb, smallint, integer, timestamptz, text) TO bragnan_app;
