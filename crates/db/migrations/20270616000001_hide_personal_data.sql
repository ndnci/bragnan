-- Personal data is taken out of what is sent to this service, for everyone who uses it (ADR-0197). What each person
-- prefers for every service is among their preferences.
ALTER TABLE model_providers ADD COLUMN mask_personal boolean NOT NULL DEFAULT false;
