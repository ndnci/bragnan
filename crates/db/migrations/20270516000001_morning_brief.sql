-- The morning brief (ADR-0159): an automation that asks the assistant what matters today, one for each person.
ALTER TABLE automations DROP CONSTRAINT automations_purpose_check;
ALTER TABLE automations ADD CONSTRAINT automations_purpose_check
    CHECK (purpose IN ('automation', 'reminder', 'alert', 'brief'));
CREATE UNIQUE INDEX automations_one_brief ON automations (user_id) WHERE purpose = 'brief';
