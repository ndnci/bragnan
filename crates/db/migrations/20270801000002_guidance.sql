-- What the assistant follows in one topic, or in one shared space (ADR-0257): instructions, files to refer to, tools it
-- does without there and, for a topic, the model that answers. Nothing here gives it anything it does not have elsewhere.

CREATE TABLE topic_guidance (
    context_id   uuid PRIMARY KEY REFERENCES contexts(id) ON DELETE CASCADE,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    words        text NOT NULL DEFAULT '' CHECK (char_length(words) <= 4000),
    tools_off    text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tools_off) <= 300),
    files        uuid[] NOT NULL DEFAULT '{}' CHECK (cardinality(files) <= 10),
    -- Not a foreign key, as in model_choices: when the provider goes, its screen says so.
    provider_id  uuid,
    model        text CHECK (char_length(model) BETWEEN 1 AND 200),
    -- Written through the assistant, once the person agreed.
    by_agent     boolean NOT NULL DEFAULT false,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((provider_id IS NULL) = (model IS NULL))
);

CREATE TABLE space_guidance (
    workspace_id uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    words        text NOT NULL DEFAULT '' CHECK (char_length(words) <= 4000),
    tools_off    text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tools_off) <= 300),
    files        uuid[] NOT NULL DEFAULT '{}' CHECK (cardinality(files) <= 10),
    updated_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);

ALTER TABLE topic_guidance ENABLE ROW LEVEL SECURITY;
CREATE POLICY topic_guidance_own ON topic_guidance FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM contexts c WHERE c.id = context_id AND c.user_id = app_user()));

-- Read by the members, whose assistants follow it; written by the owners and administrators of the space.
ALTER TABLE space_guidance ENABLE ROW LEVEL SECURITY;
CREATE POLICY space_guidance_read ON space_guidance FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY space_guidance_write ON space_guidance FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND coalesce(app_workspace_role(workspace_id) IN ('owner', 'admin'), false))
    WITH CHECK (tenant_id = app_tenant() AND coalesce(app_workspace_role(workspace_id) IN ('owner', 'admin'), false)
                AND EXISTS (SELECT 1 FROM workspaces w WHERE w.id = workspace_id AND w.kind <> 'personal'));
GRANT SELECT, INSERT, UPDATE, DELETE ON topic_guidance, space_guidance TO bragnan_app;

-- The shared space that was open when it was asked: what is followed there applies.
ALTER TABLE runs ADD COLUMN asked_in uuid REFERENCES workspaces(id) ON DELETE SET NULL;

-- Told as it changes (ADR-0189).
CREATE FUNCTION tell_of_space_guidance() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'guidance:s:' || r.workspace_id);
    RETURN NULL;
END $$;
CREATE TRIGGER topic_guidance_tell AFTER INSERT OR UPDATE OR DELETE ON topic_guidance FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('guidance');
CREATE TRIGGER space_guidance_tell AFTER INSERT OR UPDATE OR DELETE ON space_guidance FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_of_space_guidance();
