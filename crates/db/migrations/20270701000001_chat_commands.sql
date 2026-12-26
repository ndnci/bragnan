-- `/new` in a chat app (ADR-0183): what is written there after this moment starts a conversation of its own.
ALTER TABLE chat_links ADD COLUMN fresh_from timestamptz;
