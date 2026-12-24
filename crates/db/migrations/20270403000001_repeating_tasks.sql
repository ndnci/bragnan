-- Tasks that come back: marking one done makes the next one (crates/tasks/src/repeat.rs).
ALTER TABLE tasks
    ADD COLUMN repeat text CHECK (repeat IN ('daily', 'weekdays', 'weekly', 'biweekly', 'monthly', 'yearly')),
    -- The day of the month that was chosen: a shorter month does not change it.
    ADD COLUMN repeat_day smallint CHECK (repeat_day BETWEEN 1 AND 31),
    -- The done task this one comes after.
    ADD COLUMN repeated_from uuid,
    ADD CONSTRAINT tasks_repeated_from_fkey FOREIGN KEY (tenant_id, workspace_id, repeated_from)
        REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE SET NULL (repeated_from),
    -- Without a date there is nothing to count from; a subtask comes back with its task.
    ADD CONSTRAINT tasks_repeat_due CHECK (repeat IS NULL OR (due_at IS NOT NULL AND parent_id IS NULL));
CREATE UNIQUE INDEX tasks_repeated_from_idx ON tasks (repeated_from) WHERE repeated_from IS NOT NULL;

-- Reminders belong to the person who set them, and only they read them: this copies everyone's to the
-- next task, `moved` days later by the clock of `zone`. Only between a task and the one after it, for
-- someone who may change them, and never for someone who left the workspace.
CREATE FUNCTION app_repeat_task_reminders(done uuid, next uuid, moved integer, zone text) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    INSERT INTO task_reminders (id, task_id, tenant_id, workspace_id, user_id, remind_at)
    SELECT gen_random_uuid(), n.id, n.tenant_id, n.workspace_id, r.user_id, later.at
    FROM tasks o
    JOIN tasks n ON n.id = next AND n.repeated_from = o.id
    JOIN task_reminders r ON r.task_id = o.id
    JOIN memberships m ON m.workspace_id = o.workspace_id AND m.user_id = r.user_id
    CROSS JOIN LATERAL (
        SELECT (r.remind_at AT TIME ZONE zone + make_interval(days => moved)) AT TIME ZONE zone AS at
    ) later
    WHERE o.id = done AND o.tenant_id = app_tenant() AND app_can_write(o.workspace_id) AND later.at > now()
$$;
REVOKE ALL ON FUNCTION app_repeat_task_reminders(uuid, uuid, integer, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_repeat_task_reminders(uuid, uuid, integer, text) TO bragnan_app;
