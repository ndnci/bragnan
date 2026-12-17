-- Script automations (ADR-0066): the assistant writes a small program for a recurring request
-- (watch a stock, a price, new job offers), tests it in the code sandbox, and the person approves
-- it once, with the sites it may reach and what it may do without asking. The program then runs
-- on its schedule without a model; each run ends with nothing, a notification, or waking the
-- assistant with what it found.

ALTER TYPE automation_action ADD VALUE IF NOT EXISTS 'script';

-- Every version of an automation's program. A new version waits for the person's approval; the
-- approved one keeps running until then. No tool approves: only the person, on screen.
CREATE TABLE automation_scripts (
    id                 uuid PRIMARY KEY,
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id            uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    automation_id      uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    version            integer NOT NULL CHECK (version >= 1),
    language           text NOT NULL CHECK (language IN ('python', 'node')),
    code               text NOT NULL CHECK (char_length(code) BETWEEN 1 AND 100000),
    -- The only hosts the program may reach, through the sandbox's egress proxy.
    sites              text[] NOT NULL DEFAULT '{}' CHECK (cardinality(sites) <= 20),
    -- What it does, in the assistant's words, for the person to read before approving.
    summary            text NOT NULL CHECK (char_length(summary) BETWEEN 1 AND 1000),
    -- The request given to the assistant when the program wakes it.
    wake_prompt        text CHECK (wake_prompt IS NULL OR char_length(wake_prompt) <= 4000),
    -- How many times a day the program may wake the assistant (0: never).
    max_wakes_per_day  smallint NOT NULL DEFAULT 0 CHECK (max_wakes_per_day BETWEEN 0 AND 24),
    -- What the assistant may do without asking in the runs it wakes: [{tool, per_day, label}].
    permissions        jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(permissions) = 'array'),
    status             text NOT NULL DEFAULT 'pending'
                       CHECK (status IN ('pending', 'approved', 'rejected', 'superseded')),
    -- The assistant's last test run of this version: {ok, ending, log, at}.
    test               jsonb CHECK (test IS NULL OR jsonb_typeof(test) = 'object'),
    created_at         timestamptz NOT NULL DEFAULT now(),
    decided_at         timestamptz,
    UNIQUE (automation_id, version)
);
CREATE INDEX automation_scripts_user_idx ON automation_scripts (user_id);
CREATE INDEX automation_scripts_pending_idx ON automation_scripts (automation_id) WHERE status = 'pending';

ALTER TABLE automation_scripts ENABLE ROW LEVEL SECURITY;
CREATE POLICY automation_scripts_own ON automation_scripts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM automations a WHERE a.id = automation_id AND a.user_id = app_user()));
GRANT SELECT, INSERT ON automation_scripts TO bragnan_app;
GRANT UPDATE (status, decided_at, test) ON automation_scripts TO bragnan_app;

-- The approved version that runs, and what the program keeps between two runs (16 KiB at most).
ALTER TABLE automations ADD COLUMN script_id uuid REFERENCES automation_scripts(id) ON DELETE SET NULL;
ALTER TABLE automations ADD COLUMN script_state jsonb NOT NULL DEFAULT '{}'::jsonb
    CHECK (octet_length(script_state::text) <= 16384);
GRANT UPDATE (script_id, script_state) ON automations TO bragnan_app;

-- How a script run ended, what it printed (cut), and whether it read anything from the internet:
-- a run it wakes then treats that data as outside content (ADR-0039).
ALTER TABLE automation_runs ADD COLUMN script_version integer;
ALTER TABLE automation_runs ADD COLUMN ending text CHECK (ending IN ('nothing', 'notify', 'wake'));
ALTER TABLE automation_runs ADD COLUMN log text CHECK (log IS NULL OR char_length(log) <= 4000);
ALTER TABLE automation_runs ADD COLUMN outside_content boolean NOT NULL DEFAULT false;

-- Uses of an automation's permissions (the daily limits), one row per call that went through
-- without asking because of it.
CREATE TABLE automation_permission_uses (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    automation_id  uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    tool           text NOT NULL CHECK (char_length(tool) <= 64),
    run_id         uuid REFERENCES runs(id) ON DELETE SET NULL,
    used_at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX automation_permission_uses_idx ON automation_permission_uses (automation_id, tool, used_at);

ALTER TABLE automation_permission_uses ENABLE ROW LEVEL SECURITY;
CREATE POLICY automation_permission_uses_own ON automation_permission_uses FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT ON automation_permission_uses TO bragnan_app;
