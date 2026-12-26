-- What the helpers of a request tell each other (ADR-0188). A finding is kept with the request, for its helpers at work and
-- for those that start later; each one that read it says so.
ALTER TABLE run_words DROP CONSTRAINT run_words_kind_check;
ALTER TABLE run_words
    ADD CONSTRAINT run_words_kind_check CHECK (kind IN ('message', 'task', 'result', 'finding', 'heard')),
    -- Of a finding: what was found.
    ADD COLUMN words text,
    -- Of what was heard: which finding.
    ADD COLUMN heard uuid;
