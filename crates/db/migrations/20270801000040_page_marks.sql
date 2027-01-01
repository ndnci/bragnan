-- What people do in a widget of a page: a line of a checklist that is ticked, a vote in a poll (ADR-0288). What the lines are is
-- in the widget; who ticked and who voted is here, so that two people never undo each other.

CREATE TABLE page_marks (
    tile_id    uuid NOT NULL REFERENCES page_tiles(id) ON DELETE CASCADE,
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    tenant_id  uuid NOT NULL,
    -- The line or the choice, as the widget calls it.
    item       text NOT NULL CHECK (item ~ '^[a-z0-9]{1,12}$'),
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tile_id, item, user_id)
);
CREATE INDEX page_marks_page_idx ON page_marks (page_id);
CREATE INDEX page_marks_user_idx ON page_marks (user_id);

ALTER TABLE page_marks ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_marks_read ON page_marks FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IS NOT NULL);
-- Whoever sees a poll votes in it, for themselves. The rest is for who may change the page.
CREATE POLICY page_marks_insert ON page_marks FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
        AND EXISTS (SELECT 1 FROM page_tiles t WHERE t.id = tile_id AND t.page_id = page_marks.page_id
                    AND (t.kind = 'poll' OR app_page_access(t.page_id) IN ('own', 'change'))));
CREATE POLICY page_marks_delete ON page_marks FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR app_page_access(page_id) IN ('own', 'change')));
GRANT SELECT, INSERT, DELETE ON page_marks TO bragnan_app;

-- Told as they change (ADR-0189) to everyone who sees the page.
CREATE FUNCTION tell_of_mark() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_page uuid;
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN v_page := OLD.page_id; ELSE v_page := NEW.page_id; END IF;
    FOR r IN SELECT 'p:' || p.user_id AS whom FROM pages p WHERE p.id = v_page
             UNION SELECT CASE WHEN s.user_id IS NOT NULL THEN 'p:' || s.user_id ELSE 's:' || s.workspace_id END
             FROM page_shares s WHERE s.page_id = v_page LOOP
        PERFORM pg_notify('bragnan_changes', 'pages:' || r.whom);
    END LOOP;
    RETURN NULL;
END $$;
CREATE TRIGGER page_marks_tell AFTER INSERT OR DELETE ON page_marks FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_mark();
