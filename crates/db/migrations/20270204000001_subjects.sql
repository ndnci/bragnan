-- Subjects (ADR-0068): every message the assistant sends a person belongs to one subject, so
-- the inbox, the phone and the chats can keep job applications apart from stock alerts. A
-- subject is either one automation (`automation:<id>`) or a theme (`approvals`, `reminders`,
-- `tasks`, `people`, `files`, `apps`, `system`, `general`). Per subject the person chooses how
-- messages reach them: at once, in one daily digest, or silently (inbox only).
--
-- `notifications.subject` (what a notification is about, e.g. a task) is unrelated: a subject
-- here is the conversation thread a message is filed under.

CREATE TYPE subject_delivery AS ENUM ('immediate', 'digest', 'silent');

CREATE TABLE subjects (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key           text NOT NULL CHECK (key ~ '^(approvals|reminders|tasks|people|files|apps|system|general|automation:[0-9a-f-]{36})$'),
    -- The automation's name when the subject was made (kept when the automation is deleted).
    name          text CHECK (name IS NULL OR char_length(name) BETWEEN 1 AND 120),
    delivery      subject_delivery NOT NULL DEFAULT 'immediate',
    -- Local hour (profile time zone) of the daily digest.
    digest_hour   smallint NOT NULL DEFAULT 18 CHECK (digest_hour BETWEEN 0 AND 23),
    last_digest_at timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, key)
);
CREATE INDEX subjects_digest_idx ON subjects (user_id) WHERE delivery = 'digest';

ALTER TABLE subjects ENABLE ROW LEVEL SECURITY;
CREATE POLICY subjects_owner ON subjects FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
CREATE POLICY subjects_owner_update ON subjects FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT ON subjects TO bragnan_app;
GRANT UPDATE (delivery, digest_hour, updated_at) ON subjects TO bragnan_app;

ALTER TABLE notifications ADD COLUMN subject_id uuid REFERENCES subjects(id) ON DELETE CASCADE;
CREATE INDEX notifications_subject_idx ON notifications (subject_id, created_at DESC);
CREATE INDEX notifications_subject_unread_idx ON notifications (subject_id) WHERE read_at IS NULL;

-- Reminders and alerts are automations with a purpose (ADR-0068): a reminder sends its text at
-- its time (once or repeating); an alert is a program that watches something.
ALTER TABLE automations ADD COLUMN purpose text NOT NULL DEFAULT 'automation'
    CHECK (purpose IN ('automation', 'reminder', 'alert'));
CREATE INDEX automations_reminders_idx ON automations (user_id, next_run_at) WHERE purpose = 'reminder';

-- The subject a notification belongs to, from its kind and what it is about.
CREATE FUNCTION subject_key(p_kind text, p_subject jsonb) RETURNS text LANGUAGE sql IMMUTABLE AS $$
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
    WHEN p_kind LIKE 'instance.%' OR p_kind LIKE 'registry.%' THEN 'system'
    ELSE 'general'
END $$;

-- Files each new notification under its subject, creating the subject on its first message.
-- Runs for every producer (scoped `app_notify` and the system path alike). A reminder's own
-- messages (its failures, for instance) go to Reminders, not to a subject of their own.
CREATE FUNCTION notifications_file_subject() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
SET search_path = public AS $$
DECLARE
    v_key  text;
    v_name text;
    v_id   uuid;
    v_reminder boolean;
BEGIN
    IF NEW.subject_id IS NOT NULL THEN
        RETURN NEW;
    END IF;
    v_key := subject_key(NEW.kind, NEW.subject);
    IF v_key LIKE 'automation:%' THEN
        SELECT left(a.name, 120), a.purpose = 'reminder'
          INTO v_name, v_reminder
          FROM automations a
         WHERE a.id = substr(v_key, 12)::uuid AND a.user_id = NEW.user_id;
        IF v_reminder THEN
            v_key := 'reminders';
            v_name := NULL;
        END IF;
    END IF;
    INSERT INTO subjects (id, tenant_id, user_id, key, name)
    VALUES (gen_random_uuid(), NEW.tenant_id, NEW.user_id, v_key, v_name)
    ON CONFLICT (user_id, key) DO UPDATE SET name = coalesce(EXCLUDED.name, subjects.name)
    RETURNING id INTO v_id;
    NEW.subject_id := v_id;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION notifications_file_subject() FROM PUBLIC;
CREATE TRIGGER notifications_subject BEFORE INSERT ON notifications
    FOR EACH ROW EXECUTE FUNCTION notifications_file_subject();

-- Notifications from before subjects are filed now.
INSERT INTO subjects (id, tenant_id, user_id, key, name)
SELECT gen_random_uuid(), x.tenant_id, x.user_id, x.key,
       (SELECT left(a.name, 120) FROM automations a WHERE a.id::text = substr(x.key, 12))
FROM (SELECT DISTINCT n.tenant_id, n.user_id, subject_key(n.kind, n.subject) AS key FROM notifications n) x
ON CONFLICT (user_id, key) DO NOTHING;
UPDATE notifications n SET subject_id = s.id
FROM subjects s WHERE s.user_id = n.user_id AND s.key = subject_key(n.kind, n.subject) AND n.subject_id IS NULL;

-- A delivery set aside for its subject's daily digest (status `digest`), apart from the
-- account-wide email digest.
ALTER TABLE notification_deliveries ADD COLUMN subject_digest boolean NOT NULL DEFAULT false;
CREATE INDEX notification_deliveries_subject_digest_idx ON notification_deliveries (user_id)
    WHERE status = 'digest' AND subject_digest;

-- Telegram forum topics (Bot API 9.3+): one topic per subject in a person's private chat with
-- the bot, when the bot has topics turned on. System path only.
CREATE TABLE chat_subject_threads (
    link_id     uuid NOT NULL REFERENCES chat_links(id) ON DELETE CASCADE,
    subject_id  uuid NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    thread_id   bigint NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (link_id, subject_id)
);
ALTER TABLE chat_subject_threads ENABLE ROW LEVEL SECURITY;
