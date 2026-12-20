-- Learning from requests (ADR-0095): the agent keeps what worked as skills, corrects the ones that
-- did not, and every change can be seen and undone.

ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
ALTER TABLE runs ADD CONSTRAINT runs_trigger_check
    CHECK (trigger IN ('user', 'automation', 'channel', 'system', 'mcp', 'import', 'learning'));

-- Where its reviews of finished requests are written down (archived, never among the person's own).
ALTER TABLE agents
    ADD COLUMN learning_conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL;
GRANT UPDATE (learning_conversation_id) ON agents TO bragnan_app;

-- Who wrote the current text of a skill, when and why.
ALTER TABLE skills
    ADD COLUMN changed_by    text NOT NULL DEFAULT 'user'
        CHECK (changed_by IN ('user', 'agent', 'import', 'bragnan', 'catalog')),
    ADD COLUMN change_reason text CHECK (char_length(change_reason) <= 300),
    ADD COLUMN change_run_id uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- The earlier version this text was put back from.
    ADD COLUMN restored_from integer,
    ADD COLUMN changed_at    timestamptz NOT NULL DEFAULT now();
UPDATE skills SET changed_by = source, changed_at = updated_at;

-- The earlier texts of a skill.
CREATE TABLE skill_versions (
    skill_id      uuid NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    version       integer NOT NULL,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name          text NOT NULL,
    description   text NOT NULL,
    instructions  text NOT NULL,
    tools         text[] NOT NULL,
    changed_by    text NOT NULL,
    change_reason text,
    restored_from integer,
    changed_at    timestamptz NOT NULL,
    PRIMARY KEY (skill_id, version)
);
ALTER TABLE skill_versions ENABLE ROW LEVEL SECURITY;
CREATE POLICY skill_versions_own ON skill_versions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON skill_versions TO bragnan_app;

-- Which requests followed a skill, and whether they got where they were going.
CREATE TABLE skill_uses (
    skill_id  uuid NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    run_id    uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id   uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    version   integer NOT NULL,
    -- Unknown while the request goes on, and when the person stopped it.
    worked    boolean,
    used_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (skill_id, run_id)
);
CREATE INDEX skill_uses_run_idx ON skill_uses (run_id);
ALTER TABLE skill_uses ENABLE ROW LEVEL SECURITY;
CREATE POLICY skill_uses_own ON skill_uses FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON skill_uses TO bragnan_app;

-- What the agent would change, for the person to decide.
CREATE TABLE skill_changes (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    skill_id       uuid NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    kind           text NOT NULL CHECK (kind IN ('improve', 'merge', 'retire')),
    -- The skill the new text makes useless (merge).
    other_skill_id uuid REFERENCES skills(id) ON DELETE CASCADE,
    -- The version of the skill it was written from.
    based_on       integer NOT NULL,
    description    text CHECK (char_length(description) BETWEEN 1 AND 500),
    instructions   text CHECK (char_length(instructions) BETWEEN 1 AND 20000),
    tools          text[] CHECK (cardinality(tools) <= 20),
    reason         text CHECK (char_length(reason) <= 300),
    run_id         uuid REFERENCES runs(id) ON DELETE SET NULL,
    status         text NOT NULL DEFAULT 'proposed'
        CHECK (status IN ('proposed', 'accepted', 'refused', 'outdated')),
    created_at     timestamptz NOT NULL DEFAULT now(),
    decided_at     timestamptz,
    CHECK ((kind = 'retire') = (instructions IS NULL)),
    CHECK ((kind = 'merge') = (other_skill_id IS NOT NULL))
);
CREATE UNIQUE INDEX skill_changes_open_idx ON skill_changes (skill_id) WHERE status = 'proposed';
CREATE INDEX skill_changes_user_idx ON skill_changes (user_id, created_at);
ALTER TABLE skill_changes ENABLE ROW LEVEL SECURITY;
CREATE POLICY skill_changes_own ON skill_changes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON skill_changes TO bragnan_app;

-- Whoever changes a skill, and from wherever, the text it had is kept; a change written from that
-- text no longer applies.
CREATE FUNCTION skills_keep_version() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO skill_versions (skill_id, version, tenant_id, user_id, name, description, instructions, tools,
                                changed_by, change_reason, restored_from, changed_at)
    VALUES (OLD.id, OLD.version, OLD.tenant_id, OLD.user_id, OLD.name, OLD.description, OLD.instructions,
            OLD.tools, OLD.changed_by, OLD.change_reason, OLD.restored_from, OLD.changed_at)
    ON CONFLICT DO NOTHING;
    DELETE FROM skill_versions v WHERE v.skill_id = OLD.id AND v.version <= NEW.version - 51;
    UPDATE skill_changes c SET status = 'outdated', decided_at = now()
     WHERE c.status = 'proposed' AND (c.skill_id = OLD.id OR c.other_skill_id = OLD.id);
    NEW.changed_at := now();
    RETURN NEW;
END $$;
CREATE TRIGGER skills_keep_version BEFORE UPDATE ON skills FOR EACH ROW
    WHEN ((OLD.description, OLD.instructions, OLD.tools)
          IS DISTINCT FROM (NEW.description, NEW.instructions, NEW.tools))
    EXECUTE FUNCTION skills_keep_version();

-- Past conversations are searched by their words and their meaning.
CREATE INDEX messages_words_idx ON messages USING gin (to_tsvector('simple'::regconfig, content))
    WHERE NOT ephemeral;
ALTER TYPE embedding_target ADD VALUE 'message';
CREATE TRIGGER messages_drop_embeddings AFTER DELETE ON messages
    FOR EACH ROW EXECUTE FUNCTION memory_drop_embeddings('message');

-- What was learned is told with what is said of apps, where the skills are (ADR-0068).
CREATE OR REPLACE FUNCTION subject_key(p_kind text, p_subject jsonb) RETURNS text LANGUAGE sql IMMUTABLE AS $$
SELECT CASE
    WHEN p_kind LIKE 'approval.%' OR p_kind = 'automation.approval' THEN 'approvals'
    WHEN p_kind LIKE 'reminder.%' OR p_kind = 'task.reminder' THEN 'reminders'
    WHEN p_subject->>'kind' = 'automation'
         AND coalesce(p_subject->>'id', '') ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
        THEN 'automation:' || (p_subject->>'id')
    WHEN p_kind LIKE 'task.%' THEN 'tasks'
    WHEN p_kind LIKE 'person.%' THEN 'people'
    WHEN p_kind LIKE 'file.%' THEN 'files'
    WHEN p_kind LIKE 'app.%' OR p_kind LIKE 'skill.%' THEN 'apps'
    WHEN p_kind LIKE 'github.%' THEN 'github'
    WHEN p_kind LIKE 'instance.%' OR p_kind LIKE 'registry.%' THEN 'system'
    ELSE 'general'
END $$;
