-- Tasks, calendars, files, what is remembered, health, goals, bank accounts and spending come by themselves on every
-- screen, as tables do (ADR-0189).
-- Only what somebody sees is told: a row that Bragnan marks for itself (read by the assistant, being synchronized) is not.

CREATE FUNCTION tell_space_of_change() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', TG_ARGV[0] || ':s:' || r.workspace_id);
    -- What goes to another space leaves the first one.
    IF TG_OP = 'UPDATE' AND OLD.workspace_id <> NEW.workspace_id THEN
        PERFORM pg_notify('bragnan_changes', TG_ARGV[0] || ':s:' || OLD.workspace_id);
    END IF;
    RETURN NULL;
END $$;

DO $$
DECLARE
    t record;
BEGIN
    FOR t IN SELECT * FROM (VALUES
        ('tasks', 'tell_space_of_change(''tasks'')'),
        ('task_lists', 'tell_space_of_change(''tasks'')'),
        ('task_labels', 'tell_space_of_change(''tasks'')'),
        ('task_label_links', 'tell_space_of_change(''tasks'')'),
        ('task_dependencies', 'tell_space_of_change(''tasks'')'),
        ('task_links', 'tell_space_of_change(''tasks'')'),
        ('task_reminders', 'tell_person_of_change(''tasks'')'),
        ('folders', 'tell_space_of_change(''files'')'),
        ('files', 'tell_space_of_change(''files'')'),
        ('file_favorites', 'tell_person_of_change(''files'')'),
        ('calendar_events', 'tell_person_of_change(''calendar'')'),
        ('people', 'tell_person_of_change(''memory'')'),
        ('memory_finds', 'tell_person_of_change(''memory'')'),
        ('health_days', 'tell_person_of_change(''health'')'),
        ('goals', 'tell_person_of_change(''goals'')'),
        ('bank_lines', 'tell_person_of_change(''bank'')')
    ) v (name, call) LOOP
        EXECUTE format(
            'CREATE TRIGGER %I AFTER INSERT OR UPDATE OR DELETE ON %I FOR EACH ROW
                 WHEN (current_setting(''app.restoring'', true) IS DISTINCT FROM ''on'') EXECUTE FUNCTION %s',
            t.name || '_tell', t.name, t.call);
    END LOOP;
    -- These also hold what Bragnan writes for itself: only what is shown is told.
    FOR t IN SELECT * FROM (VALUES
        ('calendar_accounts', 'calendar', 'label, status, synced_at'),
        ('calendar_calendars', 'calendar', 'name, color, shown'),
        ('bank_sources', 'bank', 'label, status, synced_at, syncing_until'),
        ('bank_accounts', 'bank', 'name, bank, balance, balance_on'),
        ('memory_items', 'memory',
         'content, status, valid_to, superseded_at, conflicts_with, context_id, subject_id, shared'),
        ('entities', 'memory', 'name, aliases, description, context_id')
    ) v (name, kind, shown) LOOP
        EXECUTE format(
            'CREATE TRIGGER %I AFTER INSERT OR DELETE ON %I FOR EACH ROW
                 WHEN (current_setting(''app.restoring'', true) IS DISTINCT FROM ''on'')
                 EXECUTE FUNCTION tell_person_of_change(%L)',
            t.name || '_tell_new', t.name, t.kind);
        EXECUTE format(
            'CREATE TRIGGER %I AFTER UPDATE ON %I FOR EACH ROW
                 WHEN (current_setting(''app.restoring'', true) IS DISTINCT FROM ''on'' AND (%s) IS DISTINCT FROM (%s))
                 EXECUTE FUNCTION tell_person_of_change(%L)',
            t.name || '_tell', t.name,
            (SELECT string_agg('OLD.' || c, ', ') FROM unnest(string_to_array(t.shown, ', ')) c),
            (SELECT string_agg('NEW.' || c, ', ') FROM unnest(string_to_array(t.shown, ', ')) c),
            t.kind);
    END LOOP;
END $$;

-- What a request cost is written once; what is cleaned up later is in the sums already.
CREATE TRIGGER usage_records_tell AFTER INSERT ON usage_records FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_person_of_change('spending');
-- A limit of the whole instance or of a space belongs to nobody in particular.
CREATE TRIGGER budgets_tell AFTER INSERT OR UPDATE ON budgets FOR EACH ROW
    WHEN (NEW.user_id IS NOT NULL AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('spending');
CREATE TRIGGER budgets_tell_gone AFTER DELETE ON budgets FOR EACH ROW
    WHEN (OLD.user_id IS NOT NULL AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_person_of_change('spending');
