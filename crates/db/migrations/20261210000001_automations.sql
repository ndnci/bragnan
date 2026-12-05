-- Automations (T-002): what to do (an agent request, a task, a notification), when (a cron or
-- RRULE schedule in an IANA time zone, once, on an event, on a signed webhook, or by hand) and
-- how (concurrency, catch-up of missed runs, retries, a monthly budget). Each execution is an
-- `automation_runs` row, unique per automation and occurrence, so nothing runs twice.

CREATE TYPE automation_trigger AS ENUM ('schedule', 'once', 'event', 'webhook', 'manual');
CREATE TYPE automation_action AS ENUM ('agent_run', 'create_task', 'notify');
CREATE TYPE automation_status AS ENUM ('active', 'paused');
-- skip: drop an occurrence while one is running; queue: run it after; parallel: up to 3 at once.
CREATE TYPE automation_concurrency AS ENUM ('skip', 'queue', 'parallel');
-- After downtime: skip missed occurrences, run the latest once, or run each (at most 10).
CREATE TYPE automation_catch_up AS ENUM ('skip', 'latest', 'all');
CREATE TYPE automation_run_status AS ENUM ('queued', 'running', 'succeeded', 'failed', 'skipped', 'cancelled');

CREATE TABLE automations (
    id                     uuid PRIMARY KEY,
    tenant_id              uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id           uuid NOT NULL,
    user_id                uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name                   text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    description            text CHECK (description IS NULL OR char_length(description) <= 2000),
    -- Why it exists: shown to the agent with each run.
    goal                   text CHECK (goal IS NULL OR char_length(goal) <= 1000),
    trigger                automation_trigger NOT NULL,
    schedule_kind          text CHECK (schedule_kind IN ('cron', 'rrule')),
    schedule               text CHECK (schedule IS NULL OR char_length(schedule) <= 500),
    timezone               text NOT NULL DEFAULT 'UTC' CHECK (char_length(timezone) <= 64),
    -- DTSTART of an RRULE; no occurrence before it.
    starts_at              timestamptz NOT NULL DEFAULT now(),
    ends_at                timestamptz,
    run_at                 timestamptz,
    event_kind             text CHECK (event_kind IS NULL OR char_length(event_kind) <= 60),
    event_filter           jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(event_filter) = 'object'),
    action                 automation_action NOT NULL,
    action_config          jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(action_config) = 'object'),
    concurrency            automation_concurrency NOT NULL DEFAULT 'skip',
    catch_up               automation_catch_up NOT NULL DEFAULT 'latest',
    max_attempts           smallint NOT NULL DEFAULT 2 CHECK (max_attempts BETWEEN 1 AND 5),
    monthly_budget_micros  bigint CHECK (monthly_budget_micros IS NULL OR monthly_budget_micros >= 0),
    status                 automation_status NOT NULL DEFAULT 'active',
    -- Created by the agent (after approval) rather than by the user.
    created_by_agent       boolean NOT NULL DEFAULT false,
    next_run_at            timestamptz,
    last_run_at            timestamptz,
    created_at             timestamptz NOT NULL DEFAULT now(),
    updated_at             timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE,
    CHECK ((trigger = 'schedule') = (schedule IS NOT NULL AND schedule_kind IS NOT NULL)),
    CHECK ((trigger = 'once') = (run_at IS NOT NULL)),
    CHECK ((trigger = 'event') = (event_kind IS NOT NULL)),
    CHECK (ends_at IS NULL OR ends_at > starts_at)
);
CREATE INDEX automations_user_idx ON automations (user_id, created_at DESC);
CREATE INDEX automations_due_idx ON automations (next_run_at) WHERE status = 'active' AND next_run_at IS NOT NULL;
CREATE INDEX automations_event_idx ON automations (tenant_id, event_kind) WHERE status = 'active' AND trigger = 'event';

CREATE TABLE automation_runs (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    automation_id    uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- schedule, catch_up, once, event, webhook, manual, retry
    trigger          text NOT NULL CHECK (char_length(trigger) <= 20),
    -- The occurrence this run is for (schedule) or when it was requested.
    scheduled_for    timestamptz NOT NULL,
    -- One run per automation and key: `schedule:<instant>`, `event:<id>`, `webhook:<digest>`, …
    dedup_key        text NOT NULL CHECK (char_length(dedup_key) <= 200),
    status           automation_run_status NOT NULL DEFAULT 'queued',
    attempt          smallint NOT NULL DEFAULT 0,
    next_attempt_at  timestamptz NOT NULL DEFAULT now(),
    lease_until      timestamptz,
    -- Untrusted input (event subject, webhook payload), shown to the agent as data.
    input            jsonb,
    dry_run          boolean NOT NULL DEFAULT false,
    run_id           uuid REFERENCES runs(id) ON DELETE SET NULL,
    task_id          uuid,
    notification_id  uuid,
    cost_micros      bigint NOT NULL DEFAULT 0,
    error_code       text CHECK (error_code IS NULL OR char_length(error_code) <= 60),
    started_at       timestamptz,
    finished_at      timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (automation_id, dedup_key)
);
CREATE INDEX automation_runs_history_idx ON automation_runs (automation_id, created_at DESC);
CREATE INDEX automation_runs_due_idx ON automation_runs (next_attempt_at) WHERE status = 'queued';
CREATE INDEX automation_runs_running_idx ON automation_runs (automation_id) WHERE status = 'running';

-- Runs started by an automation say so (`trigger = 'automation'`). One agent run per automation
-- run at most: a retried execution finds the run it already started.
ALTER TABLE runs ADD COLUMN automation_id uuid REFERENCES automations(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN automation_run_id uuid UNIQUE REFERENCES automation_runs(id) ON DELETE SET NULL;

-- Internal events automations can react to (an outbox filled by triggers, read by the worker).
CREATE TABLE app_events (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    kind           text NOT NULL CHECK (char_length(kind) <= 60),
    subject        jsonb NOT NULL,
    actor_user_id  uuid,
    by_agent       boolean NOT NULL DEFAULT false,
    created_at     timestamptz NOT NULL DEFAULT now(),
    processed_at   timestamptz
);
CREATE INDEX app_events_pending_idx ON app_events (created_at) WHERE processed_at IS NULL;

CREATE FUNCTION task_events_to_app_events() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_kind text;
BEGIN
    IF NEW.kind = 'created' THEN
        v_kind := 'task.created';
    ELSIF NEW.data -> 'status' ->> 'to' = 'done' THEN
        v_kind := 'task.completed';
    ELSIF NEW.data ? 'assignee_user_id' THEN
        v_kind := 'task.assigned';
    ELSE
        RETURN NEW;
    END IF;
    -- Changes made by an automation (its task action, or its agent run) never trigger automations:
    -- no loops.
    IF coalesce(current_setting('bragnan.automation', true), '') <> '' THEN
        RETURN NEW;
    END IF;
    IF NEW.run_id IS NOT NULL AND EXISTS (SELECT 1 FROM runs r WHERE r.id = NEW.run_id AND r.automation_id IS NOT NULL) THEN
        RETURN NEW;
    END IF;
    INSERT INTO app_events (id, tenant_id, workspace_id, kind, subject, actor_user_id, by_agent)
    SELECT gen_random_uuid(), NEW.tenant_id, NEW.workspace_id, v_kind,
           jsonb_build_object('kind', 'task', 'id', t.id, 'list_id', t.list_id, 'priority', t.priority,
                              'assignee_user_id', t.assignee_user_id),
           NEW.actor_user_id, NEW.by_agent
    FROM tasks t WHERE t.id = NEW.task_id;
    RETURN NEW;
END $$;
CREATE TRIGGER task_events_app_events AFTER INSERT ON task_events
    FOR EACH ROW EXECUTE FUNCTION task_events_to_app_events();

-- Webhook signing secrets, sealed by the vault (shown once, at creation or rotation). Read and
-- written through the system path only; re-wrapped on key rotation like every sealed table.
CREATE TABLE automation_webhook_keys (
    id           uuid PRIMARY KEY REFERENCES automations(id) ON DELETE CASCADE,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    key_version  integer NOT NULL,
    wrapped_dek  bytea NOT NULL,
    ciphertext   bytea NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE automation_webhook_keys ENABLE ROW LEVEL SECURITY;
-- The app may only learn whether a secret exists (its id), never read the sealed bytes.
CREATE POLICY automation_webhook_keys_owner ON automation_webhook_keys FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM automations a WHERE a.id = automation_webhook_keys.id AND a.user_id = app_user()));
GRANT SELECT (id, tenant_id) ON automation_webhook_keys TO bragnan_app;

-- Webhook signatures already accepted (replay protection), kept for the tolerance window.
CREATE TABLE webhook_receipts (
    automation_id  uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    digest         bytea NOT NULL,
    received_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (automation_id, digest)
);

ALTER TABLE automations ENABLE ROW LEVEL SECURITY;
ALTER TABLE automation_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE app_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE webhook_receipts ENABLE ROW LEVEL SECURITY;

-- Automations act with their owner's agent: they are personal. The workspace must be one of the
-- owner's, and changing it needs write access there.
CREATE POLICY automations_owner ON automations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND app_can_write(workspace_id));
CREATE POLICY automation_runs_owner ON automation_runs FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY automation_runs_owner_update ON automation_runs FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY automation_runs_owner_insert ON automation_runs FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM automations a WHERE a.id = automation_id AND a.user_id = app_user()));

GRANT SELECT, INSERT, DELETE ON automations TO bragnan_app;
GRANT UPDATE (name, description, goal, workspace_id, trigger, schedule_kind, schedule, timezone, starts_at,
              ends_at, run_at, event_kind, event_filter, action, action_config, concurrency, catch_up,
              max_attempts, monthly_budget_micros, status, next_run_at, updated_at) ON automations TO bragnan_app;
GRANT SELECT, INSERT ON automation_runs TO bragnan_app;
GRANT UPDATE (status, finished_at, error_code, next_attempt_at, task_id) ON automation_runs TO bragnan_app;
