-- What a helper was asked for, in a few words (ADR-0123): shown around the sphere and in its window.
ALTER TABLE runs ADD COLUMN goal text CHECK (char_length(goal) BETWEEN 1 AND 160);
