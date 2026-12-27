-- What is on screen follows what changes without asking for it again and again (ADR-0189): a change tells the
-- person it belongs to (`p`), or everyone in its space (`s`), that something of a kind changed. Only that: what
-- changed is read by the person, with their rights. Several changes of one transaction are told once.

CREATE FUNCTION tell_person_of_change() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', TG_ARGV[0] || ':p:' || r.user_id);
    RETURN NULL;
END $$;

CREATE FUNCTION tell_space_of_table() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
    v_table uuid;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    IF TG_TABLE_NAME = 'data_tables' THEN v_table := r.id; ELSE v_table := r.table_id; END IF;
    PERFORM pg_notify('bragnan_changes', 'tables:s:' || r.workspace_id || ':' || v_table);
    RETURN NULL;
END $$;

-- Who joined, left or changed role hears it too: what they may see is not the same any more.
CREATE FUNCTION tell_of_member() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'people:s:' || r.workspace_id);
    PERFORM pg_notify('bragnan_changes', 'people:p:' || r.user_id);
    RETURN NULL;
END $$;

CREATE FUNCTION tell_of_invitation() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'people:p:' || r.invited_by);
    IF r.workspace_id IS NOT NULL THEN
        PERFORM pg_notify('bragnan_changes', 'people:s:' || r.workspace_id);
    END IF;
    RETURN NULL;
END $$;

-- As for the other triggers, going back to a backup is nothing that happens (`app.restoring`).
DO $$
DECLARE
    t record;
BEGIN
    FOR t IN SELECT * FROM (VALUES
        ('notifications', 'tell_person_of_change(''inbox'')'),
        ('approvals', 'tell_person_of_change(''inbox'')'),
        ('subjects', 'tell_person_of_change(''inbox'')'),
        ('automation_proposals', 'tell_person_of_change(''inbox'')'),
        ('automations', 'tell_person_of_change(''automations'')'),
        ('automation_runs', 'tell_person_of_change(''automations'')'),
        ('computer_orders', 'tell_person_of_change(''computers'')'),
        ('data_pins', 'tell_person_of_change(''tables'')'),
        ('data_tables', 'tell_space_of_table()'),
        ('data_fields', 'tell_space_of_table()'),
        ('data_rows', 'tell_space_of_table()'),
        ('data_views', 'tell_space_of_table()'),
        ('memberships', 'tell_of_member()'),
        ('invitations', 'tell_of_invitation()')
    ) v (name, call) LOOP
        EXECUTE format(
            'CREATE TRIGGER %I AFTER INSERT OR UPDATE OR DELETE ON %I FOR EACH ROW
                 WHEN (current_setting(''app.restoring'', true) IS DISTINCT FROM ''on'') EXECUTE FUNCTION %s',
            t.name || '_tell', t.name, t.call);
    END LOOP;
END $$;

-- A computer says every few seconds that it is there: only what is shown of it is told.
CREATE TRIGGER computers_tell_new AFTER INSERT OR DELETE ON computers FOR EACH ROW
    EXECUTE FUNCTION tell_person_of_change('computers');
CREATE TRIGGER computers_tell AFTER UPDATE ON computers FOR EACH ROW
    WHEN ((OLD.stream IS NULL) <> (NEW.stream IS NULL) OR OLD.paused <> NEW.paused
          OR OLD.rights <> NEW.rights OR OLD.version <> NEW.version)
    EXECUTE FUNCTION tell_person_of_change('computers');
CREATE TRIGGER sessions_computer_tell AFTER UPDATE OF revoked_at ON sessions FOR EACH ROW
    WHEN (NEW.revoked_at IS NOT NULL AND OLD.revoked_at IS NULL)
    EXECUTE FUNCTION tell_person_of_change('computers');
