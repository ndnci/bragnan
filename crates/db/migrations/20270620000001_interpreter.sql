-- What one of two people said, to be said in the language of the other (ADR-0201): the two languages, as `fr-en`.
ALTER TABLE runs ADD COLUMN interprets text CHECK (interprets ~ '^[a-z]{2}-[a-z]{2}$');
