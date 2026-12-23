-- What else a person corrects by hand teaches (ADR-0134): where they put a file the assistant made, what they
-- change in a task it created, how they rewrite an email draft before sending it.
CREATE TABLE habits (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind          text NOT NULL CHECK (kind IN ('file', 'task', 'draft')),
    field         text NOT NULL CHECK (field IN ('folder', 'list', 'labels', 'priority', 'text')),
    -- Deleting what was corrected deletes this too.
    file_id       uuid REFERENCES files(id) ON DELETE CASCADE,
    task_id       uuid REFERENCES tasks(id) ON DELETE CASCADE,
    run_id        uuid REFERENCES runs(id) ON DELETE CASCADE,
    subject_id    uuid GENERATED ALWAYS AS (coalesce(file_id, task_id)) STORED,
    workspace_id  uuid REFERENCES workspaces(id) ON DELETE CASCADE,
    -- The name of the file, the title of the task, the subject of the email.
    about         text NOT NULL CHECK (char_length(about) <= 300),
    -- What `about` has in common with others, and the family of a picture, a video or a sound.
    words         text[] NOT NULL DEFAULT '{}',
    family        text,
    -- Who the email was for.
    people        text[] NOT NULL DEFAULT '{}',
    before        jsonb NOT NULL,
    -- Unknown for a draft that was not found among the sent emails yet.
    after         jsonb,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'file') = (file_id IS NOT NULL) AND (kind = 'task') = (task_id IS NOT NULL)),
    CHECK (after IS NOT NULL OR kind = 'draft'),
    -- One for each thing and field: the last choice is the one that counts.
    UNIQUE (subject_id, field)
);
CREATE INDEX habits_user_idx ON habits (user_id, kind, field, created_at DESC);
CREATE INDEX habits_file_idx ON habits (file_id) WHERE file_id IS NOT NULL;
CREATE INDEX habits_task_idx ON habits (task_id) WHERE task_id IS NOT NULL;
CREATE INDEX habits_run_idx ON habits (run_id) WHERE run_id IS NOT NULL;
ALTER TABLE habits ENABLE ROW LEVEL SECURITY;
CREATE POLICY habits_own ON habits FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON habits TO bragnan_app;

-- How many messages of a kind were removed in a row without having been opened.
CREATE TABLE notification_habits (
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    kind        text NOT NULL,
    ignored     integer NOT NULL DEFAULT 0 CHECK (ignored >= 0),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, kind)
);
ALTER TABLE notification_habits ENABLE ROW LEVEL SECURITY;
CREATE POLICY notification_habits_own ON notification_habits FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON notification_habits TO bragnan_app;

-- What was proposed and answered, yes or no: it is never asked again.
CREATE TABLE habit_answers (
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('approval', 'notification')),
    key         text NOT NULL CHECK (char_length(key) <= 200),
    accepted    boolean NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, kind, key)
);
ALTER TABLE habit_answers ENABLE ROW LEVEL SECURITY;
CREATE POLICY habit_answers_own ON habit_answers FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON habit_answers TO bragnan_app;
