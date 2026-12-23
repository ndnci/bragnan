-- What a request for approval shows, one thing after the other: [{name, text, code}]. `code`: the language
-- of a text that is code. Empty: `summary` says everything.
ALTER TABLE approvals ADD COLUMN shown jsonb NOT NULL DEFAULT '[]';
