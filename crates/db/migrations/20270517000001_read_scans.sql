-- Scans and photos read by a model that sees (ADR-0160).

-- A document added to the memory is read outside of any conversation: its request is of a kind of its own,
-- neither remembered nor learned from, and counted like the others.
ALTER TABLE runs DROP CONSTRAINT runs_trigger_check;
ALTER TABLE runs ADD CONSTRAINT runs_trigger_check
    CHECK (trigger IN ('user', 'automation', 'channel', 'system', 'mcp', 'import', 'learning', 'teaching',
                       'reading'));

-- Where those requests are written down (archived, never among the person's own).
ALTER TABLE agents
    ADD COLUMN reading_conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL;
GRANT UPDATE (reading_conversation_id) ON agents TO bragnan_app;
