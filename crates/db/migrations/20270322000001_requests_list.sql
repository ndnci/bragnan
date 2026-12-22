-- Every request in one place (ADR-0119): what a request is for when it is not an ordinary one. `find`: the
-- person looks for one of their requests in their own words.
ALTER TABLE runs ADD COLUMN purpose text CHECK (purpose IN ('find'));

-- What a person asked themselves, the last first: the list of all their topics reads it whole.
CREATE INDEX runs_asked_idx ON runs (user_id, created_at DESC)
    WHERE parent_run_id IS NULL AND trigger IN ('user', 'channel');
