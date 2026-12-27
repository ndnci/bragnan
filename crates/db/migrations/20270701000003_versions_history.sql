-- Every version of the signed list, not only those after the one that runs, to read what each changed.
ALTER TABLE update_status ADD COLUMN published jsonb NOT NULL DEFAULT '[]';

-- When each version first ran here.
CREATE TABLE instance_versions (
    version     text PRIMARY KEY CHECK (char_length(version) <= 100),
    first_ran_at timestamptz NOT NULL DEFAULT now()
);

-- The notes of a version translated, or summed up, for who reads them: private requests of their own.
ALTER TABLE runs DROP CONSTRAINT runs_purpose_check;
ALTER TABLE runs ADD CONSTRAINT runs_purpose_check
    CHECK (purpose IN ('find', 'introduction', 'layout', 'layout_phone', 'notes_translation', 'notes_summary'));
