-- A program that talks to Bragnan like to a model (ADR-0157, `/api/v1/openai`) sends the whole conversation again with
-- each message. What the person wrote in it so far, as a SHA-256, finds the conversation to go on with.
ALTER TABLE conversations ADD COLUMN program_history bytea
    CHECK (octet_length(program_history) = 32);
CREATE INDEX conversations_program_history ON conversations (user_id, program_history)
    WHERE program_history IS NOT NULL;
