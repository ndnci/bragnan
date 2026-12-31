-- Conversations of a shared space (ADR-0271): several people write in one, and each reads what the others asked and were answered.

-- What ties them together. Nobody's conversation is opened to anybody: each member writes in one of their own, tied to the thread,
-- and what the others may read of it is given by app_thread_said() alone.
CREATE TABLE space_threads (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    title        text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
    created_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    -- When somebody last wrote in it, or was answered.
    updated_at   timestamptz NOT NULL DEFAULT now(),
    -- The automation that answers in it, for everybody in the space.
    automation_id uuid REFERENCES automations(id) ON DELETE SET NULL
);
CREATE INDEX space_threads_space_idx ON space_threads (workspace_id, updated_at DESC);
CREATE UNIQUE INDEX space_threads_automation_idx ON space_threads (automation_id, workspace_id) WHERE automation_id IS NOT NULL;

ALTER TABLE space_threads ENABLE ROW LEVEL SECURITY;
CREATE POLICY space_threads_read ON space_threads FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY space_threads_insert ON space_threads FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND created_by = app_user()
        AND app_workspace_role(workspace_id) IN ('owner', 'admin', 'member')
        AND EXISTS (SELECT 1 FROM workspaces w WHERE w.id = workspace_id AND w.kind <> 'personal')
        AND (automation_id IS NULL OR EXISTS (SELECT 1 FROM automations a WHERE a.id = automation_id AND a.user_id = app_user())));
CREATE POLICY space_threads_update ON space_threads FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_workspace_role(workspace_id) IN ('owner', 'admin', 'member'))
    WITH CHECK (tenant_id = app_tenant());
CREATE POLICY space_threads_delete ON space_threads FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant()
        AND (app_workspace_role(workspace_id) IN ('owner', 'admin')
             OR (created_by = app_user() AND app_workspace_role(workspace_id) = 'member')));
GRANT SELECT, INSERT, DELETE ON space_threads TO bragnan_app;
GRANT UPDATE (title) ON space_threads TO bragnan_app;

-- What each person has read of one, and whether they are told of what the others are answered in it.
CREATE TABLE space_thread_marks (
    thread_id uuid NOT NULL REFERENCES space_threads(id) ON DELETE CASCADE,
    user_id   uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id uuid NOT NULL,
    seen_at   timestamptz,
    told      boolean NOT NULL DEFAULT false,
    PRIMARY KEY (thread_id, user_id)
);
CREATE INDEX space_thread_marks_user_idx ON space_thread_marks (user_id);
ALTER TABLE space_thread_marks ENABLE ROW LEVEL SECURITY;
CREATE POLICY space_thread_marks_own ON space_thread_marks FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
        AND EXISTS (SELECT 1 FROM space_threads t WHERE t.id = thread_id));
GRANT SELECT, INSERT, UPDATE, DELETE ON space_thread_marks TO bragnan_app;

-- Who does not want to be told of an automation that answers a space, or wants it again: each member for themselves. Kept with the
-- automation: it is chosen before it ever answered, and lasts when its thread is deleted.
CREATE TABLE space_automation_told (
    automation_id uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL,
    told          boolean NOT NULL,
    PRIMARY KEY (automation_id, user_id)
);
CREATE INDEX space_automation_told_user_idx ON space_automation_told (user_id);
ALTER TABLE space_automation_told ENABLE ROW LEVEL SECURITY;
CREATE POLICY space_automation_told_own ON space_automation_told FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON space_automation_told TO bragnan_app;

-- The conversation of one person in a thread: private and blank, as in a group tied to a space (ADR-0221), so that nothing of the
-- person is read and nothing is learned from it. Once the thread is deleted, it goes like any private one.
ALTER TABLE conversations
    ADD COLUMN thread_id uuid REFERENCES space_threads(id) ON DELETE SET NULL,
    ADD CONSTRAINT conversations_thread_blank CHECK (thread_id IS NULL OR private = 'blank');
CREATE UNIQUE INDEX conversations_thread_idx ON conversations (thread_id, user_id) WHERE thread_id IS NOT NULL;

-- Who may read a space without writing in it writes in no thread either, whatever the program asks.
CREATE FUNCTION conversations_may_write_thread() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM space_threads t
                    WHERE t.id = NEW.thread_id AND t.workspace_id = NEW.space_id
                      AND app_workspace_role(t.workspace_id) IN ('owner', 'admin', 'member')) THEN
        RAISE EXCEPTION 'not a thread this person writes in' USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER conversations_thread_written BEFORE INSERT OR UPDATE OF thread_id ON conversations FOR EACH ROW
    WHEN (NEW.thread_id IS NOT NULL AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION conversations_may_write_thread();

-- What a member of the space reads of a thread: who asked, what, what was answered, and the names of the files. Never the steps, the
-- tools, the model nor the cost, which stay with whoever asked. The latest first, before a moment.
CREATE FUNCTION app_thread_said(p_thread uuid, p_before timestamptz, p_limit int)
RETURNS TABLE (run_id uuid, user_id uuid, who text, automation text, asked text, asked_at timestamptz, status text, answer text,
               answered_at timestamptz, files text[])
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT r.id, r.user_id, u.display_name, o.name,
           -- Without what an automation adds to its request for its owner alone.
           CASE WHEN o.id IS NULL THEN q.content ELSE coalesce(o.action_config ->> 'prompt', '') END,
           r.created_at, r.status::text,
           a.content, a.created_at,
           coalesce((SELECT array_agg(f.name ORDER BY x.position) FROM message_attachments x JOIN files f ON f.id = x.file_id
                      WHERE x.message_id = q.id), '{}')
      FROM space_threads t
      JOIN conversations v ON v.thread_id = t.id AND v.forget_at IS NULL
      JOIN runs r ON r.conversation_id = v.id AND r.parent_run_id IS NULL
      JOIN messages q ON q.id = r.input_message_id
      JOIN users u ON u.id = r.user_id
      LEFT JOIN automations o ON o.id = r.automation_id
      LEFT JOIN LATERAL (SELECT m.content, m.created_at FROM messages m
                          WHERE m.run_id = r.id AND m.role = 'agent' AND r.status IN ('succeeded', 'failed', 'cancelled')
                          ORDER BY m.created_at DESC, m.id DESC LIMIT 1) a ON true
     WHERE t.id = p_thread AND t.tenant_id = app_tenant() AND t.workspace_id = ANY (app_workspaces())
       AND (p_before IS NULL OR r.created_at < p_before)
       -- One that speaks only when something is new found nothing: nobody hears of it.
       AND NOT EXISTS (SELECT 1 FROM automation_runs n WHERE n.run_id = r.id AND n.ending = 'nothing')
     ORDER BY r.created_at DESC, r.id DESC LIMIT least(greatest(p_limit, 1), 100)
$$;
REVOKE ALL ON FUNCTION app_thread_said(uuid, timestamptz, int) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_thread_said(uuid, timestamptz, int) TO bragnan_app;

-- The automations that answer everybody in a space, as its members see them: whose they are, when they come, where they answer. What
-- they are given, what they cost and how their runs went stay with their owner.
CREATE FUNCTION app_space_automations(p_space uuid)
RETURNS TABLE (id uuid, name text, who text, mine boolean, trigger automation_trigger, schedule_kind text, schedule text,
               timezone text, run_at timestamptz, event_kind text, status automation_status, next_run_at timestamptz,
               last_run_at timestamptz, thread_id uuid, told boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT a.id, a.name, u.display_name, a.user_id = app_user(), a.trigger, a.schedule_kind, a.schedule, a.timezone, a.run_at,
           a.event_kind, a.status, a.next_run_at, a.last_run_at, t.id, coalesce(o.told, true)
      FROM automations a
      JOIN users u ON u.id = a.user_id
      LEFT JOIN space_threads t ON t.automation_id = a.id AND t.workspace_id = a.workspace_id
      LEFT JOIN space_automation_told o ON o.automation_id = a.id AND o.user_id = app_user()
     WHERE a.workspace_id = p_space AND a.tenant_id = app_tenant() AND p_space = ANY (app_workspaces())
       AND a.action_config -> 'for_space' = 'true'::jsonb
     ORDER BY a.name, a.id LIMIT 200
$$;
REVOKE ALL ON FUNCTION app_space_automations(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_space_automations(uuid) TO bragnan_app;

-- Who runs the space pauses one of somebody else there. Its owner alone changes it, and lets it go on.
CREATE FUNCTION app_pause_space_automation(p_space uuid, p_automation uuid)
RETURNS TABLE (user_id uuid, name text, locale text)
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    UPDATE automations a SET status = 'paused', next_run_at = NULL, updated_at = now()
      FROM users u
     WHERE a.id = p_automation AND a.workspace_id = p_space AND a.tenant_id = app_tenant() AND u.id = a.user_id
       AND a.action_config -> 'for_space' = 'true'::jsonb AND a.status = 'active'
       AND app_workspace_role(p_space) IN ('owner', 'admin')
    RETURNING a.user_id, a.name, u.locale
$$;
REVOKE ALL ON FUNCTION app_pause_space_automation(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_pause_space_automation(uuid, uuid) TO bragnan_app;

-- Told as it goes to everybody in the space (ADR-0189): a thread that begins, changes or goes, and each request in it.
CREATE FUNCTION tell_of_thread() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'threads:s:' || r.workspace_id || ':' || r.id);
    RETURN NULL;
END $$;
CREATE TRIGGER space_threads_tell AFTER INSERT OR UPDATE OR DELETE ON space_threads FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_thread();

-- A request that is asked or that ends moves its thread to the top, which tells of it.
CREATE FUNCTION thread_goes_on() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    UPDATE space_threads t SET updated_at = now()
      FROM conversations v WHERE v.id = NEW.conversation_id AND t.id = v.thread_id;
    RETURN NULL;
END $$;
CREATE TRIGGER runs_thread_asked AFTER INSERT ON runs FOR EACH ROW
    WHEN (NEW.parent_run_id IS NULL AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION thread_goes_on();
CREATE TRIGGER runs_thread_state AFTER UPDATE OF status ON runs FOR EACH ROW
    WHEN (NEW.parent_run_id IS NULL AND OLD.status IS DISTINCT FROM NEW.status
          AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION thread_goes_on();

-- An automation that answers a space is on the screen of all its members: made, changed, paused or gone, they are told. Moved to
-- another space or kept for its owner again, the one it leaves is told too.
CREATE FUNCTION tell_of_space_automation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' AND OLD.action_config -> 'for_space' = 'true'::jsonb THEN
        PERFORM pg_notify('bragnan_changes', 'threads:s:' || OLD.workspace_id || ':' || OLD.id);
    END IF;
    IF TG_OP <> 'DELETE' AND NEW.action_config -> 'for_space' = 'true'::jsonb THEN
        PERFORM pg_notify('bragnan_changes', 'threads:s:' || NEW.workspace_id || ':' || NEW.id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER automations_tell_space AFTER INSERT OR UPDATE OR DELETE ON automations FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_space_automation();
