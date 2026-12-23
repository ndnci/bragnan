-- What a person's own filing teaches (ADR-0134): each request they moved to another topic, or kept where it
-- was when another one was proposed. The words stay in the message: deleting it deletes this too.
CREATE TABLE topic_corrections (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- One for each request: the last place chosen is the one that counts.
    message_id  uuid NOT NULL UNIQUE REFERENCES messages(id) ON DELETE CASCADE,
    -- Where the person wants it.
    context_id  uuid NOT NULL REFERENCES contexts(id) ON DELETE CASCADE,
    -- Where it had been filed, or would have been.
    refused_id  uuid REFERENCES contexts(id) ON DELETE SET NULL,
    -- They refused a topic of its own for it.
    refused_new boolean NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (refused_id IS DISTINCT FROM context_id)
);
CREATE INDEX topic_corrections_user_idx ON topic_corrections (user_id, created_at DESC);
CREATE INDEX topic_corrections_context_idx ON topic_corrections (context_id);
CREATE INDEX topic_corrections_refused_idx ON topic_corrections (refused_id) WHERE refused_id IS NOT NULL;
ALTER TABLE topic_corrections ENABLE ROW LEVEL SECURITY;
CREATE POLICY topic_corrections_own ON topic_corrections FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON topic_corrections TO bragnan_app;
