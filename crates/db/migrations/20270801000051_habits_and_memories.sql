-- Habits on a page, and the pictures taken on this day in earlier years (ADR-0304).

-- ── Habits ──────────────────────────────────────────────────────────────────────────────────

-- The days somebody did a habit. What the habits are is in the widget. Nobody reads the days of somebody else, whoever's page it
-- is. Without a reference to the widget: one that is taken away comes back with its days when somebody goes back.
CREATE TABLE page_habits (
    tile_id    uuid NOT NULL,
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL,
    -- The habit, as the widget calls it.
    item       text NOT NULL CHECK (item ~ '^[a-z0-9]{1,12}$'),
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    day        date NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tile_id, user_id, item, day)
);
CREATE INDEX page_habits_page_idx ON page_habits (page_id);
CREATE INDEX page_habits_user_idx ON page_habits (user_id);
CREATE INDEX page_habits_day_idx ON page_habits (day);

ALTER TABLE page_habits ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_habits_read ON page_habits FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user() AND app_page_access(page_id) IS NOT NULL);
CREATE POLICY page_habits_insert ON page_habits FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND app_page_access(page_id) IS NOT NULL
        AND EXISTS (SELECT 1 FROM page_tiles t
                    WHERE t.id = tile_id AND t.page_id = page_habits.page_id AND t.kind = 'habits'));
CREATE POLICY page_habits_delete ON page_habits FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON page_habits TO bragnan_app;

-- Told as they change (ADR-0189), to that person alone.
CREATE FUNCTION tell_of_habit() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    PERFORM pg_notify('bragnan_changes', 'pages:p:' || CASE WHEN TG_OP = 'DELETE' THEN OLD.user_id ELSE NEW.user_id END);
    RETURN NULL;
END $$;
CREATE TRIGGER page_habits_tell AFTER INSERT OR DELETE ON page_habits FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_habit();

-- ── The day a picture was taken ─────────────────────────────────────────────────────────────

-- What the camera wrote in it, or the day in its name; a job reads each version once.
ALTER TABLE file_versions ADD COLUMN taken_on date, ADD COLUMN taken_read_at timestamptz;
CREATE INDEX file_versions_taken_unread_idx ON file_versions (id)
    WHERE taken_read_at IS NULL AND mime LIKE 'image/%';

-- The day of a year as a number, 1231 for the last one.
CREATE FUNCTION taken_day(p_day date) RETURNS integer
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $$
    SELECT (extract(month FROM p_day) * 100 + extract(day FROM p_day))::integer
$$;
CREATE INDEX file_versions_taken_day_idx ON file_versions (taken_day(taken_on)) WHERE taken_on IS NOT NULL;

-- Told once it is known: an open page shows the picture then.
CREATE FUNCTION tell_of_taken() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    PERFORM pg_notify('bragnan_changes', 'files:s:' || f.workspace_id) FROM files f WHERE f.id = NEW.file_id;
    RETURN NULL;
END $$;
CREATE TRIGGER file_versions_tell_taken AFTER UPDATE OF taken_on ON file_versions FOR EACH ROW
    WHEN (NEW.taken_on IS DISTINCT FROM OLD.taken_on AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION tell_of_taken();
