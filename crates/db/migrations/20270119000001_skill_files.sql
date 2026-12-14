-- Skill folders (ADR-0053, amending ADR-0019): a skill may carry text files under references/
-- (read by the agent) and scripts/ (run only in the code sandbox, asked every time). They belong
-- to the skill's owner, like the skill.

CREATE TABLE skill_files (
    skill_id   uuid NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    path       text NOT NULL CHECK (
                   path ~ '^(references|scripts)/[A-Za-z0-9._/-]+$'
                   AND char_length(path) <= 90
                   AND path !~ '(^|/)\.\.?(/|$)'
                   AND path !~ '//'),
    content    text NOT NULL CHECK (octet_length(content) <= 131072),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (skill_id, path)
);

CREATE INDEX skill_files_owner ON skill_files (tenant_id, user_id);

ALTER TABLE skill_files ENABLE ROW LEVEL SECURITY;
CREATE POLICY skill_files_own ON skill_files FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM skills s WHERE s.id = skill_id));
GRANT SELECT, INSERT, UPDATE, DELETE ON skill_files TO bragnan_app;
