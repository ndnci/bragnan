-- A message asked again to another model, to compare its answer (ADR-0200). Until the person keeps it (`chosen_at`), it is
-- beside the conversation: no card, no search, and nothing goes on from it.
ALTER TABLE runs ADD COLUMN compared boolean NOT NULL DEFAULT false;
