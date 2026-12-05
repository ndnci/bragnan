-- Tasks (T-001) and the notification inbox (T-003).
--
-- Tasks belong to a workspace: every member reads them; owners, admins and members change them;
-- viewers only read. A task without a list is in the inbox. Subtasks are tasks with a parent.
-- "Blocked" is computed from unfinished dependencies, never stored. Every change is recorded in
-- task_events with its actor (a user, or the user's agent and the run that acted).

CREATE TYPE task_status AS ENUM ('todo', 'in_progress', 'done', 'cancelled');
CREATE TYPE task_list_kind AS ENUM ('list', 'project');
CREATE TYPE task_link_kind AS ENUM ('run', 'memory', 'source', 'person', 'context', 'url');

-- Whether the current user may change rows of a workspace.
CREATE FUNCTION app_can_write(ws uuid) RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = public AS
$$ SELECT coalesce(app_workspace_role(ws) IN ('owner', 'admin', 'member'), false) $$;
GRANT EXECUTE ON FUNCTION app_can_write(uuid) TO bragnan_app;

CREATE TABLE task_lists (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL,
    kind          task_list_kind NOT NULL DEFAULT 'list',
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    description   text CHECK (description IS NULL OR char_length(description) <= 4000),
    -- One of the interface's named colours.
    color         text NOT NULL DEFAULT 'violet' CHECK (color IN ('violet', 'blue', 'green', 'amber', 'red', 'grey')),
    position      double precision NOT NULL DEFAULT 0,
    archived_at   timestamptz,
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, workspace_id, id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX task_lists_ws_idx ON task_lists (workspace_id, position);

CREATE TABLE task_labels (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL,
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    color         text NOT NULL DEFAULT 'grey' CHECK (color IN ('violet', 'blue', 'green', 'amber', 'red', 'grey')),
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, workspace_id, id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX task_labels_name_idx ON task_labels (workspace_id, lower(name));

CREATE TABLE tasks (
    id                 uuid PRIMARY KEY,
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id       uuid NOT NULL,
    list_id            uuid,
    parent_id          uuid,
    title              text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 300),
    notes              text CHECK (notes IS NULL OR char_length(notes) <= 20000),
    status             task_status NOT NULL DEFAULT 'todo',
    -- 0 none, 1 low, 2 medium, 3 high, 4 urgent.
    priority           smallint NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 4),
    -- A due day, with or without a time (`due_has_time`); stored as an instant.
    due_at             timestamptz,
    due_has_time       boolean NOT NULL DEFAULT false,
    -- Manual progress (0–100). With subtasks the interface shows the share of finished ones.
    progress           smallint NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 100),
    assignee_user_id   uuid REFERENCES users(id) ON DELETE SET NULL,
    -- Assigned to the agent of `assignee_user_id` (or of the creator when no user is set).
    assignee_agent     boolean NOT NULL DEFAULT false,
    position           double precision NOT NULL DEFAULT 0,
    -- Created by an agent without being asked: waits in the inbox until a person accepts it.
    needs_review       boolean NOT NULL DEFAULT false,
    created_by         uuid REFERENCES users(id) ON DELETE SET NULL,
    created_by_agent   boolean NOT NULL DEFAULT false,
    created_run_id     uuid REFERENCES runs(id) ON DELETE SET NULL,
    completed_at       timestamptz,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    tsv                tsvector GENERATED ALWAYS AS (to_tsvector('simple', title || ' ' || coalesce(notes, ''))) STORED,
    UNIQUE (tenant_id, workspace_id, id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE,
    -- A list and a parent always belong to the same workspace as the task.
    FOREIGN KEY (tenant_id, workspace_id, list_id) REFERENCES task_lists(tenant_id, workspace_id, id) ON DELETE SET NULL (list_id),
    FOREIGN KEY (tenant_id, workspace_id, parent_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE,
    CHECK (parent_id IS NULL OR parent_id <> id),
    CHECK ((status = 'done') = (completed_at IS NOT NULL))
);
CREATE INDEX tasks_ws_idx ON tasks (workspace_id, status, position);
CREATE INDEX tasks_list_idx ON tasks (list_id, position) WHERE list_id IS NOT NULL;
CREATE INDEX tasks_parent_idx ON tasks (parent_id) WHERE parent_id IS NOT NULL;
CREATE INDEX tasks_due_idx ON tasks (due_at) WHERE due_at IS NOT NULL AND status IN ('todo', 'in_progress');
CREATE INDEX tasks_assignee_idx ON tasks (assignee_user_id) WHERE assignee_user_id IS NOT NULL;
CREATE INDEX tasks_tsv_idx ON tasks USING gin (tsv);

-- The assignee must be a member of the task's workspace.
CREATE FUNCTION tasks_check_assignee() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public AS $$
BEGIN
    IF NEW.assignee_user_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM memberships m WHERE m.workspace_id = NEW.workspace_id AND m.user_id = NEW.assignee_user_id
    ) THEN
        RAISE EXCEPTION 'assignee is not a member of the workspace' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER tasks_assignee_member BEFORE INSERT OR UPDATE OF assignee_user_id, workspace_id ON tasks
    FOR EACH ROW EXECUTE FUNCTION tasks_check_assignee();

CREATE TABLE task_label_links (
    task_id       uuid NOT NULL,
    label_id      uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    PRIMARY KEY (task_id, label_id),
    FOREIGN KEY (tenant_id, workspace_id, task_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, workspace_id, label_id) REFERENCES task_labels(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX task_label_links_label_idx ON task_label_links (label_id);

-- `task_id` waits for `depends_on`. Cycles are refused by the application in the same transaction.
CREATE TABLE task_dependencies (
    task_id       uuid NOT NULL,
    depends_on    uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (task_id, depends_on),
    CHECK (task_id <> depends_on),
    FOREIGN KEY (tenant_id, workspace_id, task_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, workspace_id, depends_on) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX task_dependencies_on_idx ON task_dependencies (depends_on);

-- Links to runs, memories, documents, people, topics or web pages. The target is checked when the
-- link is made (in the caller's scope); a link never grants access to its target.
CREATE TABLE task_links (
    id            uuid PRIMARY KEY,
    task_id       uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    kind          task_link_kind NOT NULL,
    target_id     uuid,
    url           text CHECK (url IS NULL OR (char_length(url) <= 2000 AND url ~ '^https?://')),
    title         text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 300),
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'url') = (url IS NOT NULL AND target_id IS NULL)),
    CHECK (kind = 'url' OR target_id IS NOT NULL),
    FOREIGN KEY (tenant_id, workspace_id, task_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX task_links_task_idx ON task_links (task_id);
CREATE UNIQUE INDEX task_links_unique_idx ON task_links (task_id, kind, coalesce(target_id::text, url));

-- Personal reminders: each one belongs to the user who set it, even on a shared task.
CREATE TABLE task_reminders (
    id            uuid PRIMARY KEY,
    task_id       uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    remind_at     timestamptz NOT NULL,
    sent_at       timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id, task_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX task_reminders_due_idx ON task_reminders (remind_at) WHERE sent_at IS NULL;
CREATE INDEX task_reminders_task_idx ON task_reminders (task_id);

CREATE TABLE task_events (
    id            uuid PRIMARY KEY,
    task_id       uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    workspace_id  uuid NOT NULL,
    actor_user_id uuid REFERENCES users(id) ON DELETE SET NULL,
    -- The user's agent acted (in `run_id`), not the user directly.
    by_agent      boolean NOT NULL DEFAULT false,
    run_id        uuid REFERENCES runs(id) ON DELETE SET NULL,
    kind          text NOT NULL CHECK (char_length(kind) <= 60),
    data          jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id, task_id) REFERENCES tasks(tenant_id, workspace_id, id) ON DELETE CASCADE
);
CREATE INDEX task_events_task_idx ON task_events (task_id, created_at);

ALTER TABLE task_lists ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_labels ENABLE ROW LEVEL SECURITY;
ALTER TABLE tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_label_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_dependencies ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_reminders ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_events ENABLE ROW LEVEL SECURITY;

-- Members read; writers (owner, admin, member) change. Events are append-only for writers.
CREATE POLICY task_lists_read ON task_lists FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_lists_write ON task_lists FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY task_labels_read ON task_labels FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_labels_write ON task_labels FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY tasks_read ON tasks FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY tasks_write ON tasks FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY task_label_links_read ON task_label_links FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_label_links_write ON task_label_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY task_dependencies_read ON task_dependencies FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_dependencies_write ON task_dependencies FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY task_links_read ON task_links FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_links_write ON task_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY task_reminders_owner ON task_reminders FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_events_read ON task_events FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY task_events_append ON task_events FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id)
                AND (actor_user_id IS NULL OR actor_user_id = app_user()));

GRANT SELECT, INSERT, UPDATE, DELETE ON task_lists, task_labels, tasks, task_label_links, task_dependencies,
    task_links, task_reminders TO bragnan_app;
GRANT SELECT, INSERT ON task_events TO bragnan_app;

-- ── Notifications (T-003) ──────────────────────────────────────────────────
-- One inbox per user. `dedup_key` makes producers idempotent (a retried job never notifies
-- twice); `group_key` lets the interface and channels fold bursts of the same kind together.

CREATE TYPE notification_priority AS ENUM ('low', 'normal', 'high');

CREATE TABLE notifications (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- e.g. task.reminder, task.assigned, task.review, approval.requested, person.birthday.
    kind          text NOT NULL CHECK (kind ~ '^[a-z_]+\.[a-z_]+$' AND char_length(kind) <= 60),
    title         text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 300),
    body          text CHECK (body IS NULL OR char_length(body) <= 2000),
    -- What it is about, for the interface: {"kind": "task", "id": "..."}.
    subject       jsonb NOT NULL DEFAULT '{}'::jsonb,
    priority      notification_priority NOT NULL DEFAULT 'normal',
    group_key     text CHECK (group_key IS NULL OR char_length(group_key) <= 200),
    dedup_key     text CHECK (dedup_key IS NULL OR char_length(dedup_key) <= 200),
    read_at       timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX notifications_dedup_idx ON notifications (user_id, dedup_key) WHERE dedup_key IS NOT NULL;
CREATE INDEX notifications_inbox_idx ON notifications (user_id, created_at DESC);
CREATE INDEX notifications_unread_idx ON notifications (user_id) WHERE read_at IS NULL;

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
-- Users read and mark their own notifications; producers write through the system path.
CREATE POLICY notifications_owner ON notifications FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY notifications_owner_update ON notifications FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY notifications_owner_delete ON notifications FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, DELETE ON notifications TO bragnan_app;
GRANT UPDATE (read_at) ON notifications TO bragnan_app;

-- Notifies a user from inside the caller's transaction (so a notification exists only if the
-- change that caused it is committed). Allowed for oneself and for people who share a workspace
-- with the caller. Idempotent on `dedup_key`. Returns the new id, or NULL when it already existed.
CREATE FUNCTION app_notify(target uuid, p_kind text, p_title text, p_body text, p_subject jsonb,
                           p_priority notification_priority, p_group_key text, p_dedup_key text)
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    new_id uuid := gen_random_uuid();
BEGIN
    IF app_user() IS NULL THEN
        RAISE EXCEPTION 'no user in scope' USING ERRCODE = '42501';
    END IF;
    IF target <> app_user() AND NOT EXISTS (
        SELECT 1 FROM memberships m
        WHERE m.user_id = target AND m.tenant_id = app_tenant() AND m.workspace_id = ANY (app_workspaces())
    ) THEN
        RAISE EXCEPTION 'cannot notify this user' USING ERRCODE = '42501';
    END IF;
    INSERT INTO notifications (id, tenant_id, user_id, kind, title, body, subject, priority, group_key, dedup_key)
    VALUES (new_id, app_tenant(), target, p_kind, p_title, p_body, coalesce(p_subject, '{}'::jsonb),
            coalesce(p_priority, 'normal'), p_group_key, p_dedup_key)
    ON CONFLICT (user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    RETURN new_id;
END $$;
REVOKE ALL ON FUNCTION app_notify(uuid, text, text, text, jsonb, notification_priority, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_notify(uuid, text, text, text, jsonb, notification_priority, text, text) TO bragnan_app;
