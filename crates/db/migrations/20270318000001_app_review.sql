-- The security review of an app draft before it is sent to a catalog (ADR-0115).

-- The last review: {revision, state, problem, findings, files, at}. It counts for its revision only.
ALTER TABLE app_drafts ADD COLUMN review jsonb;

-- Where the reviews are written down (archived, never among the person's own conversations). Their
-- runs are started by the system, without a parent.
ALTER TABLE agents
    ADD COLUMN review_conversation_id uuid REFERENCES conversations(id) ON DELETE SET NULL;
GRANT UPDATE (review_conversation_id) ON agents TO bragnan_app;
