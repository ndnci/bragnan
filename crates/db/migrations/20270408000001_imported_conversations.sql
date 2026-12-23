-- Imported conversations keep all that was in them (ADR-0135): what the other agent did on its way to
-- an answer goes with that answer, and a conversation says what it was there.

-- The model, the reasoning, the tools used and the files shown (`ImportedExtra`). Null for what is
-- said here.
ALTER TABLE messages ADD COLUMN imported jsonb;

ALTER TABLE conversations
    -- `chat`: a person took part; `branch`: went another way from its parent; `helper`: work the
    -- other agent gave to one of its own; `automation`: run by itself.
    ADD COLUMN import_kind text CHECK (import_kind IN ('chat', 'branch', 'helper', 'automation')),
    -- The `import_key` of the conversation it came from.
    ADD COLUMN import_parent text CHECK (import_parent IS NULL OR char_length(import_parent) <= 300),
    -- Where it took place, as the other agent names it.
    ADD COLUMN import_channel text CHECK (import_channel IS NULL OR char_length(import_channel) <= 100);

-- What was imported before was read as conversations of a person.
UPDATE conversations SET import_kind = 'chat' WHERE imported_from IS NOT NULL;
CREATE INDEX conversations_import_parent ON conversations (tenant_id, user_id, import_parent)
    WHERE import_parent IS NOT NULL;
