-- Agent loop: model-turn checkpoints, tool calls, tool policy, approvals and kill switches (ADR-0009).

-- Runs: sub-agents (bounded depth), pause, plan, stop reason.
ALTER TABLE runs
    ADD COLUMN parent_run_id   uuid REFERENCES runs(id) ON DELETE CASCADE,
    ADD COLUMN depth           smallint NOT NULL DEFAULT 0 CHECK (depth BETWEEN 0 AND 2),
    ADD COLUMN pause_requested boolean NOT NULL DEFAULT false,
    ADD COLUMN plan            jsonb,
    ADD COLUMN stop_reason     text;
CREATE INDEX runs_parent_idx ON runs (parent_run_id) WHERE parent_run_id IS NOT NULL;

-- The model transcript of a run, appended after every model turn and every batch of tool results.
-- On resume it is replayed, so completed turns are never sent to the model or executed again.
-- Messages may contain user content: they are never exposed through the public event log.
CREATE TABLE run_turns (
    run_id      uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    seq         integer NOT NULL CHECK (seq > 0),
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    message     jsonb NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, seq)
);

-- One tool step per model tool call; the result is kept for replay after a crash.
ALTER TABLE run_steps
    ADD COLUMN tool_call_id text CHECK (tool_call_id IS NULL OR char_length(tool_call_id) <= 200),
    ADD COLUMN tool_result  jsonb;
CREATE UNIQUE INDEX run_steps_tool_call_idx ON run_steps (run_id, tool_call_id) WHERE tool_call_id IS NOT NULL;

-- Tool policy: rules written by the user (directly, or by answering an approval with "remember").
-- The agent has no tool that writes here (the registry refuses policy-scoped tools).
CREATE TYPE policy_decision AS ENUM ('allow', 'ask', 'deny');

CREATE TABLE tool_policies (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tool        text NOT NULL CHECK (tool ~ '^[a-z0-9_]{1,64}$'),
    decision    policy_decision NOT NULL,
    origin      text NOT NULL CHECK (origin IN ('user', 'approval')),
    expires_at  timestamptz,
    max_uses    integer CHECK (max_uses IS NULL OR max_uses > 0),
    uses        integer NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    revoked_at  timestamptz
);
-- At most one active rule per user and tool.
CREATE UNIQUE INDEX tool_policies_active_idx ON tool_policies (tenant_id, user_id, tool) WHERE revoked_at IS NULL;

CREATE TYPE approval_status AS ENUM ('pending', 'approved', 'denied', 'expired', 'cancelled');

CREATE TABLE approvals (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    run_id        uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    step_id       uuid NOT NULL REFERENCES run_steps(id) ON DELETE CASCADE,
    tool          text NOT NULL,
    tool_call_id  text NOT NULL,
    risk          text NOT NULL CHECK (risk IN ('low', 'sensitive', 'critical')),
    -- Human-readable description of the action and its redacted arguments.
    summary       text NOT NULL CHECK (char_length(summary) <= 2000),
    arguments     jsonb NOT NULL DEFAULT '{}'::jsonb,
    status        approval_status NOT NULL DEFAULT 'pending',
    remember      text CHECK (remember IS NULL OR remember IN ('once', 'day', 'always')),
    expires_at    timestamptz NOT NULL,
    decided_at    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, tool_call_id)
);
CREATE INDEX approvals_pending_idx ON approvals (tenant_id, user_id, created_at DESC) WHERE status = 'pending';

-- Per-agent kill switch: while set, runs stop and no tool is executed.
ALTER TABLE agents ADD COLUMN halted_at timestamptz;

-- Instance-wide settings (single row). Readable by everyone; changed only by instance administrators.
CREATE TABLE instance_settings (
    id             boolean PRIMARY KEY DEFAULT true CHECK (id),
    agents_halted  boolean NOT NULL DEFAULT false,
    updated_at     timestamptz NOT NULL DEFAULT now()
);
INSERT INTO instance_settings (id) VALUES (true);

CREATE FUNCTION set_agents_halted(p_halted boolean) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can halt all agents' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET agents_halted = p_halted, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_agents_halted(boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_agents_halted(boolean) TO bragnan_app;

ALTER TABLE run_turns ENABLE ROW LEVEL SECURITY;
ALTER TABLE tool_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE approvals ENABLE ROW LEVEL SECURITY;
ALTER TABLE instance_settings ENABLE ROW LEVEL SECURITY;

CREATE POLICY run_turns_owner ON run_turns FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
CREATE POLICY tool_policies_owner ON tool_policies FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY approvals_owner ON approvals FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY instance_settings_read ON instance_settings FOR SELECT TO bragnan_app USING (true);

GRANT SELECT, INSERT ON run_turns TO bragnan_app;
GRANT SELECT, INSERT, UPDATE ON tool_policies, approvals TO bragnan_app;
GRANT SELECT ON instance_settings TO bragnan_app;
