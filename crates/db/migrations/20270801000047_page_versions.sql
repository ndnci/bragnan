-- What a page was before it was changed (ADR-0291): one version for all that a request of the assistant changed, or for what a person
-- changed in one go. Going back to one is a change like another, which can be taken back too.

CREATE TABLE page_versions (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    page_id     uuid NOT NULL,
    tenant_id   uuid NOT NULL,
    -- Whose page it is.
    user_id     uuid NOT NULL,
    -- Who changed it then, and the request of the assistant that did it for them.
    by_user     uuid REFERENCES users(id) ON DELETE SET NULL,
    by_agent    boolean NOT NULL DEFAULT false,
    run_id      uuid REFERENCES runs(id) ON DELETE SET NULL,
    -- It was kept because the page went back to an earlier one: nothing joins it.
    going_back  boolean NOT NULL DEFAULT false,
    -- The page as it was: its name, icon, colour, picture, and its widgets with what was ticked in them.
    was         jsonb NOT NULL CHECK (jsonb_typeof(was) = 'object'),
    created_at  timestamptz NOT NULL DEFAULT clock_timestamp(),
    -- The last change that joined it.
    changed_at  timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (tenant_id, user_id, page_id) REFERENCES pages(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE INDEX page_versions_page_idx ON page_versions (page_id, created_at DESC);
CREATE INDEX page_versions_age_idx ON page_versions (changed_at);
CREATE INDEX page_versions_run_idx ON page_versions (run_id) WHERE run_id IS NOT NULL;
CREATE INDEX page_versions_by_idx ON page_versions (by_user) WHERE by_user IS NOT NULL;

ALTER TABLE page_versions ENABLE ROW LEVEL SECURITY;
-- Somebody who may change a page of another person takes back what they did themselves: what it held before it was shared with them
-- is not theirs to read.
CREATE POLICY page_versions_read ON page_versions FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user()
        OR (by_user = app_user() AND app_page_access(page_id) = 'change')));
GRANT SELECT ON page_versions TO bragnan_app;

CREATE FUNCTION app_page_as_it_is(p_page uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT jsonb_build_object(
        'name', p.name, 'icon', p.icon, 'colour', p.colour,
        'picture', (SELECT jsonb_build_object('id', b.id, 'ready', b.ready, 'fit', b.fit, 'blurred', b.blurred, 'veil', b.veil)
                    FROM page_pictures b WHERE b.page_id = p.id AND b.current),
        'tiles', coalesce((
            SELECT jsonb_agg(jsonb_build_object('id', t.id, 'kind', t.kind, 'title', t.title, 'colour', t.colour,
                                                'config', t.config, 'x', t.x, 'y', t.y, 'w', t.w, 'h', t.h) ORDER BY t.y, t.x, t.id)
            FROM page_tiles t WHERE t.page_id = p.id), '[]'::jsonb),
        'ticked', coalesce((
            SELECT jsonb_agg(jsonb_build_object('tile_id', m.tile_id, 'item', m.item, 'user_id', m.user_id,
                                                'created_at', m.created_at))
            FROM page_marks m WHERE m.page_id = p.id), '[]'::jsonb))
    FROM pages p WHERE p.id = p_page AND app_page_access(p.id) IN ('own', 'change')
$$;
REVOKE ALL ON FUNCTION app_page_as_it_is(uuid) FROM PUBLIC;

-- Called before anything of a page changes, by whoever may change it. Not for a page made in this very transaction.
CREATE FUNCTION app_keep_page_version(p_page uuid, p_run uuid, p_going_back boolean, p_most integer) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    v_last page_versions;
BEGIN
    IF coalesce(app_page_access(p_page), 'see') NOT IN ('own', 'change')
       OR EXISTS (SELECT 1 FROM pages WHERE id = p_page AND created_at = now()) THEN
        RETURN;
    END IF;
    SELECT * INTO v_last FROM page_versions WHERE page_id = p_page ORDER BY created_at DESC, id DESC LIMIT 1;
    IF FOUND AND NOT p_going_back AND NOT v_last.going_back AND v_last.by_user = app_user()
       AND v_last.by_agent = (p_run IS NOT NULL) AND v_last.run_id IS NOT DISTINCT FROM p_run
       AND (p_run IS NOT NULL OR v_last.changed_at > now() - interval '10 minutes') THEN
        UPDATE page_versions SET changed_at = clock_timestamp() WHERE id = v_last.id;
        RETURN;
    END IF;
    INSERT INTO page_versions (page_id, tenant_id, user_id, by_user, by_agent, run_id, going_back, was)
    SELECT p.id, p.tenant_id, p.user_id, app_user(), p_run IS NOT NULL,
           (SELECT r.id FROM runs r WHERE r.id = p_run), p_going_back, app_page_as_it_is(p.id)
    FROM pages p WHERE p.id = p_page;
    DELETE FROM page_versions v WHERE v.page_id = p_page AND v.id NOT IN (
        SELECT k.id FROM page_versions k WHERE k.page_id = p_page ORDER BY k.created_at DESC, k.id DESC LIMIT p_most);
END $$;
REVOKE ALL ON FUNCTION app_keep_page_version(uuid, uuid, boolean, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_keep_page_version(uuid, uuid, boolean, integer) TO bragnan_app;

-- What was ticked and voted in the widgets that came back, for the people and the lines that are still there. The others keep theirs.
CREATE FUNCTION app_page_marks_back(p_version uuid, p_tiles uuid[]) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    INSERT INTO page_marks (tile_id, page_id, tenant_id, item, user_id, created_at)
    SELECT t.id, t.page_id, t.tenant_id, m.item, u.id, m.created_at
    FROM page_versions v
    CROSS JOIN LATERAL jsonb_to_recordset(v.was -> 'ticked')
        AS m (tile_id uuid, item text, user_id uuid, created_at timestamptz)
    JOIN page_tiles t ON t.id = m.tile_id AND t.page_id = v.page_id
    JOIN users u ON u.id = m.user_id
    WHERE v.id = p_version AND m.tile_id = ANY (p_tiles) AND app_page_access(v.page_id) IN ('own', 'change')
      AND (v.user_id = app_user() OR v.by_user = app_user())
    ON CONFLICT DO NOTHING
$$;
REVOKE ALL ON FUNCTION app_page_marks_back(uuid, uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_page_marks_back(uuid, uuid[]) TO bragnan_app;

-- The picture of an earlier version stays with it, for as long as it can come back.
CREATE OR REPLACE FUNCTION app_tidy_page_pictures(p_page uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    DELETE FROM page_pictures b
     WHERE b.page_id = p_page AND NOT b.current AND app_page_access(p_page) IN ('own', 'change')
       AND NOT EXISTS (SELECT 1 FROM public_pages w WHERE w.page_id = p_page AND w.shown #>> '{picture,id}' = b.id::text)
       AND NOT EXISTS (SELECT 1 FROM page_versions v WHERE v.page_id = p_page AND v.was #>> '{picture,id}' = b.id::text)
$$;
