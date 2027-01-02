-- Texts that Bragnan keeps up to date on a page (ADR-0307): automations with a purpose of their own.
ALTER TABLE automations DROP CONSTRAINT automations_purpose_check;
ALTER TABLE automations ADD CONSTRAINT automations_purpose_check
    CHECK (purpose IN ('automation', 'reminder', 'alert', 'brief', 'page'));

-- When its owner last looked at the text: one that nobody reads is not written for ever.
ALTER TABLE automations ADD COLUMN looked_at timestamptz;
GRANT UPDATE (looked_at) ON automations TO bragnan_app;

-- Which pages show what an automation writes.
CREATE INDEX page_tiles_written_idx ON page_tiles ((config->>'automation_id')) WHERE kind = 'written';
