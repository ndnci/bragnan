-- The first conversation: the person does not know where to begin, and the assistant gets to know them with a
-- few short questions. What follows in the conversation has the same purpose until something is saved.
ALTER TABLE runs DROP CONSTRAINT runs_purpose_check;
ALTER TABLE runs ADD CONSTRAINT runs_purpose_check CHECK (purpose IN ('find', 'introduction'));

-- The card of the person themselves among those of the people they know: one at most.
ALTER TABLE people ADD COLUMN is_self boolean NOT NULL DEFAULT false;
CREATE UNIQUE INDEX people_self_idx ON people (user_id) WHERE is_self;
