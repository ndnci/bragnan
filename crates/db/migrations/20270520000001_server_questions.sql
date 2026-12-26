-- A tool server may ask the person something before it goes on (ADR-0164). The question waits like an approval;
-- the call is made again with the answer.
ALTER TABLE approvals
    -- Who asks and what: `{server, questions: [...]}`. NULL for an approval.
    ADD COLUMN question     jsonb,
    -- The server's own, given back as it is. Never sent to a browser.
    ADD COLUMN server_state text CHECK (octet_length(server_state) <= 65536),
    -- What the person answered, as the server expects it. Forgotten once the call was made.
    ADD COLUMN reply        jsonb,
    ADD CONSTRAINT approvals_question_check
        CHECK (question IS NOT NULL OR (server_state IS NULL AND reply IS NULL));
