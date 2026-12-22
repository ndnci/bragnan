-- Private requests (ADR-0118): a conversation that is deleted whole some time after its last message.

ALTER TABLE conversations
    -- `with_memory`: answered with what is known of the person, nothing is learned. `blank`: without it.
    ADD COLUMN private text CHECK (private IN ('with_memory', 'blank')),
    -- The person asked for it to go now: it goes as soon as nothing of it works any more.
    ADD COLUMN forget_at timestamptz,
    ADD CONSTRAINT conversations_forget_private CHECK (forget_at IS NULL OR private IS NOT NULL);

CREATE INDEX conversations_private_idx ON conversations (updated_at) WHERE private IS NOT NULL;
