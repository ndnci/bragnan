-- The person let the next versions of an automation's program run without asking them, within what they
-- approved (ADR-0187). Only the person sets it.

ALTER TABLE automations ADD COLUMN script_always boolean NOT NULL DEFAULT false;

GRANT UPDATE (script_always) ON automations TO bragnan_app;
