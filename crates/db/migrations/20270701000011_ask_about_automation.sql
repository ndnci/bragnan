-- The automation a conversation is about, when it was started from it (ADR-0187). Without a reference: what was said stays when
-- the automation is deleted, and is then a conversation like any other.

ALTER TABLE conversations ADD COLUMN automation_id uuid;
