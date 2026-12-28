-- Bragnan looks at an import before the person starts it, and finishes the work afterwards (ADR-0233): the conversation
-- where it does both, and the few words it leaves above the list of what was found.
ALTER TABLE agent_imports
    ADD COLUMN conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL,
    ADD COLUMN summary text CHECK (char_length(summary) <= 2000);
CREATE INDEX agent_imports_conversation ON agent_imports (conversation_id) WHERE conversation_id IS NOT NULL;
