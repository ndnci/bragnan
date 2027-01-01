-- Data of pages that is read in an API its owner connected (ADR-0289). What was read last is kept, so that every widget and
-- everyone who sees the page has it, while only a screen of the owner asks for it again, with their key.

ALTER TABLE page_values
    ADD COLUMN read_at     timestamptz,
    -- The last time it was asked, whatever came of it.
    ADD COLUMN asked_at    timestamptz,
    -- In a row. After a few, only its owner asks again, by hand.
    ADD COLUMN failures    integer NOT NULL DEFAULT 0 CHECK (failures BETWEEN 0 AND 100),
    -- Why the last reading failed: a stable code.
    ADD COLUMN failed_with text CHECK (failed_with ~ '^[a-z_]{1,40}$'),
    -- Its owner chose this address themselves, or agreed to it: it is read even when their rule for APIs is to be asked.
    ADD COLUMN approved_at timestamptz;

ALTER TABLE page_values DROP CONSTRAINT page_values_check;
ALTER TABLE page_values ADD CONSTRAINT page_values_typed_or_read
    CHECK (source IS NULL OR value IS NULL OR (source ->> 'from') IS NOT DISTINCT FROM 'api');

GRANT UPDATE (read_at, asked_at, failures, failed_with, approved_at) ON page_values TO bragnan_app;

-- Somebody who may change a page changes what its data are worth when that is typed: never what they are, nor what was read.
CREATE OR REPLACE FUNCTION page_values_only_worth() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF current_user = 'bragnan_app' AND OLD.user_id <> app_user()
       AND ((NEW.label, NEW.shape, NEW.source, NEW.everywhere, NEW.position,
             NEW.read_at, NEW.asked_at, NEW.failures, NEW.failed_with, NEW.approved_at)
            IS DISTINCT FROM (OLD.label, OLD.shape, OLD.source, OLD.everywhere, OLD.position,
                              OLD.read_at, OLD.asked_at, OLD.failures, OLD.failed_with, OLD.approved_at)
            OR (OLD.source IS NOT NULL AND NEW.value IS DISTINCT FROM OLD.value)) THEN
        RAISE EXCEPTION 'only the value of data that belongs to somebody else changes' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END $$;

-- That it is being asked is nobody's news: only what came of it is told.
DROP TRIGGER page_values_tell ON page_values;
CREATE TRIGGER page_values_tell AFTER INSERT OR DELETE ON page_values FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_value();
CREATE TRIGGER page_values_tell_changed AFTER UPDATE ON page_values FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on'
          AND NEW.asked_at IS NOT DISTINCT FROM OLD.asked_at)
    EXECUTE FUNCTION tell_of_value();
