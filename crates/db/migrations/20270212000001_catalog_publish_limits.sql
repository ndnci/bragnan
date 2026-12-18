-- Who may send apps to the public catalog, and how often (ADR-0076). Administrators only by
-- default: an instance where anyone can sign up must not become a way to flood the catalog's
-- reviewers. The quotas themselves are in crates/apps/src/limits.rs; this counts what they need
-- across the whole instance, which a person's own rows (RLS) do not show.

ALTER TABLE instance_settings
    ADD COLUMN apps_publishers text NOT NULL DEFAULT 'admins'
        CHECK (apps_publishers IN ('admins', 'everyone', 'nobody'));

CREATE FUNCTION set_app_publishers(p_publishers text)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change who publishes apps' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings SET apps_publishers = p_publishers, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_app_publishers(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_app_publishers(text) TO bragnan_app;

-- Publications of the last 24 hours (their times, oldest first) and those still waiting for
-- review: the caller's, and the whole instance's. Counts and times only, never what was sent.
CREATE FUNCTION app_publish_counts(
    OUT mine_recent timestamptz[], OUT mine_pending integer,
    OUT all_recent timestamptz[], OUT all_pending integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT
        coalesce(array_agg(created_at ORDER BY created_at)
                 FILTER (WHERE user_id = app_user() AND created_at > now() - interval '24 hours'), '{}'),
        (count(*) FILTER (WHERE user_id = app_user() AND status = 'pending'))::integer,
        coalesce(array_agg(created_at ORDER BY created_at)
                 FILTER (WHERE created_at > now() - interval '24 hours'), '{}'),
        (count(*) FILTER (WHERE status = 'pending'))::integer
    FROM app_publications
$$;
REVOKE ALL ON FUNCTION app_publish_counts() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_publish_counts() TO bragnan_app;

CREATE INDEX app_publications_recent ON app_publications (created_at DESC);
