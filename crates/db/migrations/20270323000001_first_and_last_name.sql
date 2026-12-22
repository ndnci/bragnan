-- First name and last name apart (ADR-0120). `display_name`, the whole name, stays: everything that shows
-- a person reads it, and the database keeps it in step with the two others.
ALTER TABLE users
    ADD COLUMN first_name text CHECK (length(first_name) BETWEEN 1 AND 120),
    ADD COLUMN last_name text NOT NULL DEFAULT '' CHECK (length(last_name) <= 120);

-- Two names of 120 characters and the space between them.
ALTER TABLE users DROP CONSTRAINT users_display_name_check;
ALTER TABLE users ADD CONSTRAINT users_display_name_check CHECK (length(display_name) BETWEEN 1 AND 241);

-- "Ahliman HUSEYNOV" is Ahliman, then HUSEYNOV: the first word, and all the others. The whole name stays as it
-- was written.
UPDATE users
SET first_name = coalesce(nullif(substring(btrim(display_name) FROM '^\S+'), ''), display_name),
    last_name = left(btrim(regexp_replace(btrim(display_name), '^\S+', '')), 120);

ALTER TABLE users ALTER COLUMN first_name SET NOT NULL;

-- Whoever writes the two names gets the whole one, and whoever writes only the whole one, such as an older
-- version of Bragnan after an update was undone, gets the two others.
CREATE FUNCTION users_name_in_step() RETURNS trigger LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF NEW.first_name IS NULL
        OR (TG_OP = 'UPDATE'
            AND NEW.display_name IS DISTINCT FROM OLD.display_name
            AND NEW.first_name = OLD.first_name
            AND NEW.last_name = OLD.last_name)
    THEN
        NEW.first_name := coalesce(nullif(substring(btrim(NEW.display_name) FROM '^\S+'), ''), NEW.display_name);
        NEW.last_name := btrim(regexp_replace(btrim(NEW.display_name), '^\S+', ''));
    ELSIF TG_OP = 'INSERT'
        OR NEW.first_name <> OLD.first_name
        OR NEW.last_name <> OLD.last_name
    THEN
        NEW.display_name := btrim(NEW.first_name || ' ' || NEW.last_name);
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER users_name_in_step BEFORE INSERT OR UPDATE OF display_name, first_name, last_name ON users
    FOR EACH ROW EXECUTE FUNCTION users_name_in_step();

GRANT UPDATE (first_name, last_name) ON users TO bragnan_app;
