-- The order of the model providers of a person, or of those lent to everyone (ADR-0251): the first that answers is the
-- default, the others take over in this order. Empty: after the others, in the order they were added.
ALTER TABLE model_providers ADD COLUMN place smallint CHECK (place >= 0);
