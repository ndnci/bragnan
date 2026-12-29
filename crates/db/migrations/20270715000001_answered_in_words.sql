-- What waited for the person was settled by a message they wrote instead of answering it (ADR-0241).
ALTER TABLE approvals ADD COLUMN in_words boolean NOT NULL DEFAULT false;
