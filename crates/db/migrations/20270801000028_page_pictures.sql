-- A picture behind a page (ADR-0266): a light one made from a file, kept here, so that whoever sees the page sees it without
-- being given the file; or one of those that come with Bragnan, which only has its name here.
CREATE TABLE page_pictures (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    page_id       uuid NOT NULL,
    tenant_id     uuid NOT NULL,
    -- Whose page it is; the file can be that of somebody who may change the page.
    user_id       uuid NOT NULL,
    file_id       uuid REFERENCES files(id) ON DELETE SET NULL,
    -- One of contracts/backgrounds.json.
    ready         text CHECK (ready ~ '^[a-z][a-z0-9-]{0,39}$'),
    content_type  text CHECK (content_type IN ('image/png', 'image/jpeg')),
    bytes         bytea CHECK (octet_length(bytes) BETWEEN 1 AND 1572864),
    -- How it is placed, and what keeps the words on it readable.
    fit           text NOT NULL DEFAULT 'fill' CHECK (fit IN ('fill', 'whole', 'repeat')),
    blurred       boolean NOT NULL DEFAULT false,
    veil          text NOT NULL DEFAULT 'medium' CHECK (veil IN ('light', 'medium', 'strong')),
    -- The one the page has now. Another one stays only as long as visitors of the web see it.
    current       boolean NOT NULL DEFAULT true,
    created_at    timestamptz NOT NULL DEFAULT now(),
    -- Nothing is left of a file that is gone.
    CHECK (bytes IS NULL OR (file_id IS NOT NULL AND content_type IS NOT NULL)),
    CHECK (ready IS NULL OR file_id IS NULL),
    FOREIGN KEY (tenant_id, user_id, page_id) REFERENCES pages(tenant_id, user_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX page_pictures_current_idx ON page_pictures (page_id) WHERE current;
CREATE INDEX page_pictures_page_idx ON page_pictures (page_id);
CREATE INDEX page_pictures_file_idx ON page_pictures (file_id) WHERE file_id IS NOT NULL;

CREATE FUNCTION page_picture_forgets_file() RETURNS trigger
LANGUAGE plpgsql SET search_path = public AS $$
BEGIN
    IF NEW.file_id IS NULL THEN NEW.bytes := NULL; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER page_pictures_forget BEFORE UPDATE OF file_id ON page_pictures
    FOR EACH ROW EXECUTE FUNCTION page_picture_forgets_file();

ALTER TABLE page_pictures ENABLE ROW LEVEL SECURITY;
CREATE POLICY page_pictures_read ON page_pictures FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IS NOT NULL);
CREATE POLICY page_pictures_insert ON page_pictures FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'));
CREATE POLICY page_pictures_update ON page_pictures FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'))
    WITH CHECK (tenant_id = app_tenant());
CREATE POLICY page_pictures_delete ON page_pictures FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND app_page_access(page_id) IN ('own', 'change'));
GRANT SELECT, INSERT, DELETE ON page_pictures TO bragnan_app;
GRANT UPDATE (fit, blurred, veil, current) ON page_pictures TO bragnan_app;

-- Whether a picture is still there: one that comes with Bragnan always is, a file is when it is not in the trash and not found
-- dangerous. Reads the files without their
-- row-level security: who sees a page does not always see the file.
CREATE FUNCTION app_page_picture_there(p_picture uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT EXISTS (
        SELECT 1 FROM page_pictures b LEFT JOIN files f ON f.id = b.file_id
        WHERE b.id = p_picture
          AND (b.ready IS NOT NULL OR (b.bytes IS NOT NULL AND f.deleted_at IS NULL AND f.scan_status <> 'infected'))
    )
$$;
REVOKE ALL ON FUNCTION app_page_picture_there(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_page_picture_there(uuid) TO bragnan_app;

-- Deletes the pictures a page no longer has, but the one its copy on the web shows: somebody who may change the page does not see
-- that copy, which is its owner's.
CREATE FUNCTION app_tidy_page_pictures(p_page uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = public AS $$
    DELETE FROM page_pictures b
     WHERE b.page_id = p_page AND NOT b.current AND app_page_access(p_page) IN ('own', 'change')
       AND NOT EXISTS (SELECT 1 FROM public_pages w WHERE w.page_id = p_page AND w.shown #>> '{picture,id}' = b.id::text)
$$;
REVOKE ALL ON FUNCTION app_tidy_page_pictures(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_tidy_page_pictures(uuid) TO bragnan_app;

-- Told as it changes to everyone who sees the page, like the rest of it.
CREATE TRIGGER page_pictures_tell AFTER INSERT OR UPDATE OR DELETE ON page_pictures FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on') EXECUTE FUNCTION tell_of_page();

-- So does a file that goes to the trash, or comes back from it.
CREATE FUNCTION tell_of_page_picture_file() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    b record;
    s record;
BEGIN
    FOR b IN SELECT page_id, user_id FROM page_pictures WHERE file_id = NEW.id AND current LOOP
        PERFORM pg_notify('bragnan_changes', 'pages:p:' || b.user_id);
        FOR s IN SELECT user_id, workspace_id FROM page_shares WHERE page_id = b.page_id LOOP
            PERFORM pg_notify('bragnan_changes', CASE WHEN s.user_id IS NOT NULL THEN 'pages:p:' || s.user_id
                                                     ELSE 'pages:s:' || s.workspace_id END);
        END LOOP;
    END LOOP;
    RETURN NULL;
END $$;
CREATE TRIGGER files_tell_page_pictures AFTER UPDATE OF deleted_at, scan_status ON files FOR EACH ROW
    WHEN (OLD.deleted_at IS DISTINCT FROM NEW.deleted_at OR OLD.scan_status IS DISTINCT FROM NEW.scan_status)
    EXECUTE FUNCTION tell_of_page_picture_file();
