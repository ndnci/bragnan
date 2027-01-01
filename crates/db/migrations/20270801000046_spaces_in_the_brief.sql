-- What the automations of shared spaces answer, told in the morning brief of each member (ADR-0274).

-- In the brief of this member (true), always alone (false), or as their brief says for what comes before it. For themselves alone, like
-- `told`.
ALTER TABLE space_automation_told
    ALTER COLUMN told SET DEFAULT true,
    ADD COLUMN in_brief boolean;

-- An answer kept from one person until their brief, which quotes it. Without a brief in the end, it is sent as it would have been. The
-- server alone reads this: the answer is in the conversation of the space all along.
CREATE TABLE brief_answers (
    run_id        uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    automation_id uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    -- When the brief comes.
    brief_at      timestamptz NOT NULL,
    -- The notice, as it is sent if the brief does not come.
    kind          text NOT NULL,
    title         text NOT NULL,
    body          text NOT NULL,
    subject       jsonb NOT NULL,
    group_key     text,
    dedup_key     text NOT NULL,
    -- The run of the brief that quotes it.
    brief_run_id  uuid REFERENCES automation_runs(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, user_id)
);
CREATE INDEX brief_answers_user_idx ON brief_answers (user_id, brief_at);
ALTER TABLE brief_answers ENABLE ROW LEVEL SECURITY;

-- The automations that answer everybody in the shared spaces of the caller, with what says whether their brief can tell them: their
-- times, and what the caller chose. Never what they ask nor what they cost.
CREATE FUNCTION app_spaces_in_brief()
RETURNS TABLE (id uuid, name text, workspace_id uuid, space text, trigger automation_trigger, schedule_kind text, schedule text,
               timezone text, starts_at timestamptz, ends_at timestamptz, told boolean, in_brief boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT a.id, a.name, w.id, w.name, a.trigger, a.schedule_kind, a.schedule, a.timezone, a.starts_at, a.ends_at,
           coalesce(o.told, true), o.in_brief
      FROM automations a
      JOIN workspaces w ON w.id = a.workspace_id AND w.kind <> 'personal'
      LEFT JOIN space_automation_told o ON o.automation_id = a.id AND o.user_id = app_user()
     WHERE a.tenant_id = app_tenant() AND a.workspace_id = ANY (app_workspaces()) AND a.status = 'active'
       AND a.action = 'agent_run' AND a.action_config -> 'for_space' = 'true'::jsonb
     ORDER BY w.name, a.name, a.id LIMIT 200
$$;
REVOKE ALL ON FUNCTION app_spaces_in_brief() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_spaces_in_brief() TO bragnan_app;
