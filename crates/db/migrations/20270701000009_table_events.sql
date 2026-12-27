-- What happens in a table can start an automation (ADR-0182): a row is added, or a column takes a value.
--
-- An event is written only when an active automation waits for it: a table can receive thousands of rows in a day, and
-- most tables start nothing. It names the row and what was just chosen (a choice, tags, a ticked box), never the texts
-- of the row: the action reads them if it needs them.

CREATE INDEX automations_table_idx ON automations ((event_filter ->> 'table_id'))
    WHERE trigger = 'event' AND event_kind IN ('table.row_added', 'table.value_set');

CREATE FUNCTION data_row_events_to_app_events() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_table uuid;
    v_name  text;
    v_set   jsonb;
BEGIN
    -- What an automation wrote (its own action, or its agent run) never starts an automation: no loops. Nor do the rows
    -- of a file that is imported: `bragnan.quiet` is set by that transaction alone.
    IF coalesce(current_setting('bragnan.automation', true), '') <> ''
       OR coalesce(current_setting('bragnan.quiet', true), '') <> '' THEN
        RETURN NEW;
    END IF;
    SELECT r.table_id, t.name INTO v_table, v_name
    FROM data_rows r JOIN data_tables t ON t.id = r.table_id WHERE r.id = NEW.row_id;
    IF NOT EXISTS (SELECT 1 FROM automations a
                   WHERE a.trigger = 'event' AND a.event_kind IN ('table.row_added', 'table.value_set')
                     AND a.event_filter ->> 'table_id' = v_table::text
                     AND a.status = 'active' AND a.tenant_id = NEW.tenant_id) THEN
        RETURN NEW;
    END IF;
    IF NEW.run_id IS NOT NULL AND EXISTS (SELECT 1 FROM runs r WHERE r.id = NEW.run_id AND r.automation_id IS NOT NULL) THEN
        RETURN NEW;
    END IF;

    -- {"<key of the column>": ["<what it has now and did not have>"]}
    SELECT coalesce(jsonb_object_agg(n.key, n.now), '{}'::jsonb) INTO v_set
    FROM (
        SELECT f.key,
               CASE f.kind
                   WHEN 'choice' THEN jsonb_build_array(d.value -> 1)
                   WHEN 'checkbox' THEN jsonb_build_array(coalesce(d.value ->> 1, 'false'))
                   ELSE (SELECT coalesce(jsonb_agg(x.value), '[]'::jsonb)
                         FROM jsonb_array_elements(
                                  CASE jsonb_typeof(d.value -> 1) WHEN 'array' THEN d.value -> 1 ELSE '[]'::jsonb END) x
                         WHERE NOT (CASE jsonb_typeof(d.value -> 0) WHEN 'array' THEN d.value -> 0 ELSE '[]'::jsonb END
                                    @> jsonb_build_array(x.value)))
               END AS now
        FROM jsonb_each(NEW.data) d
        JOIN data_fields f ON f.table_id = v_table AND f.key = d.key
        WHERE f.kind IN ('choice', 'tags', 'checkbox')
          -- An emptied choice is no value.
          AND (f.kind <> 'choice' OR jsonb_typeof(d.value -> 1) = 'string')
    ) n
    WHERE jsonb_array_length(n.now) > 0;

    INSERT INTO app_events (id, tenant_id, workspace_id, kind, subject, actor_user_id, by_agent)
    SELECT gen_random_uuid(), NEW.tenant_id, NEW.workspace_id, k.kind,
           jsonb_build_object('kind', 'table_row', 'id', NEW.row_id, 'table_id', v_table, 'table', v_name, 'set', v_set),
           NEW.actor_user_id, NEW.by_agent
    FROM (VALUES ('table.row_added'), ('table.value_set')) k (kind)
    WHERE EXISTS (SELECT 1 FROM automations a
                  WHERE a.trigger = 'event' AND a.event_kind = k.kind AND a.status = 'active'
                    AND a.tenant_id = NEW.tenant_id AND a.workspace_id = NEW.workspace_id
                    AND a.event_filter ->> 'table_id' = v_table::text
                    AND (CASE k.kind
                             WHEN 'table.row_added' THEN NEW.kind = 'created'
                             ELSE v_set -> (a.event_filter ->> 'field') ? (a.event_filter ->> 'value')
                         END));
    RETURN NEW;
END $$;
CREATE TRIGGER data_row_events_app_events AFTER INSERT ON data_row_events FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION data_row_events_to_app_events();
