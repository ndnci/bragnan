-- The browsers of the helpers of a request, when they have a lighter one of their own (ADR-0161): they are counted
-- apart from the others a person has open.
ALTER TABLE browser_sessions ADD COLUMN light boolean NOT NULL DEFAULT false;
