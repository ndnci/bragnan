-- Comments written beside a file come by themselves to whoever has it open (ADR-0189).
-- The space is that of the file, which whoever comments on it reads.
CREATE FUNCTION tell_space_of_comment() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
    v_space uuid;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    SELECT workspace_id INTO v_space FROM files WHERE id = r.file_id;
    -- The file went, and its comments with it: nobody has them on screen.
    IF v_space IS NOT NULL THEN
        PERFORM pg_notify('bragnan_changes', 'comments:s:' || v_space || ':' || r.file_id);
    END IF;
    RETURN NULL;
END $$;

CREATE TRIGGER file_comments_tell AFTER INSERT OR UPDATE OR DELETE ON file_comments FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_space_of_comment();
