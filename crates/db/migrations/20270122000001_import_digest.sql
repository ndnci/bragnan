-- Reading what was imported (ADR-0056): after an import, Bragnan reads each imported document and
-- conversation the way it reads anything else (context routing, memory with provenance, people,
-- entities and relations), one piece at a time, in runs that may only use the memory tools.

-- The runs that read an import.
ALTER TABLE runs DROP CONSTRAINT IF EXISTS runs_trigger_check;
ALTER TABLE runs ADD CONSTRAINT runs_trigger_check
    CHECK (trigger IN ('user', 'automation', 'channel', 'system', 'mcp', 'import'));

ALTER TABLE agent_imports
    -- `none`: nothing to read or the person chose not to; `running`; `paused` (see the reason);
    -- `done`; `cancelled`.
    ADD COLUMN digest_status text NOT NULL DEFAULT 'none'
        CHECK (digest_status IN ('none', 'running', 'paused', 'done', 'cancelled')),
    -- Why it is paused: `person`, `private_mode`, `budget` or `no_model`.
    ADD COLUMN digest_reason text CHECK (digest_reason IS NULL OR char_length(digest_reason) <= 40),
    -- What the person chose to have read.
    ADD COLUMN digest_scope jsonb,
    -- The archived conversation the reading runs belong to.
    ADD COLUMN digest_conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL,
    ADD COLUMN digest_started_at timestamptz,
    ADD COLUMN digest_report jsonb;

-- One document or conversation to read. Long ones are read in segments, one run each. The text is
-- never copied here: it is read from the memory document or the imported conversation.
CREATE TABLE agent_import_pieces (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    import_id       uuid NOT NULL REFERENCES agent_imports(id) ON DELETE CASCADE,
    position        integer NOT NULL,
    -- `instructions`, `memory`, `document` or `conversation`.
    kind            text NOT NULL CHECK (kind IN ('instructions', 'memory', 'document', 'conversation')),
    title           text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 300),
    source_id       uuid REFERENCES sources(id) ON DELETE SET NULL,
    conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL,
    context_id      uuid REFERENCES contexts(id) ON DELETE SET NULL,
    est_tokens      integer NOT NULL DEFAULT 0 CHECK (est_tokens >= 0),
    segments        integer CHECK (segments IS NULL OR segments >= 0),
    segments_done   integer NOT NULL DEFAULT 0 CHECK (segments_done >= 0),
    status          text NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'running', 'done', 'failed', 'skipped')),
    -- The run reading the current segment, and every run that read this piece.
    current_run_id  uuid REFERENCES runs(id) ON DELETE SET NULL,
    run_ids         uuid[] NOT NULL DEFAULT '{}',
    error           text CHECK (error IS NULL OR char_length(error) <= 300),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (import_id, position)
);

CREATE INDEX agent_import_pieces_next ON agent_import_pieces (import_id, status, position);
CREATE INDEX agent_import_pieces_run ON agent_import_pieces (current_run_id) WHERE current_run_id IS NOT NULL;

ALTER TABLE agent_import_pieces ENABLE ROW LEVEL SECURITY;
CREATE POLICY agent_import_pieces_own ON agent_import_pieces FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON agent_import_pieces TO bragnan_app;
