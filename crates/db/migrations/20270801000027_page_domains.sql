-- A domain of the instance that opens one page on the web, instead of sending its visitors to the main domain (ADR-0270).

ALTER TABLE instance_domains
    -- An administrator lets the people of the instance put a page there.
    ADD COLUMN for_pages boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT instance_domains_pages_proved CHECK (NOT for_pages OR status <> 'pending');

-- One page at most for each domain. A domain that goes away leaves the page at its other address.
ALTER TABLE public_pages
    ADD COLUMN domain_id uuid UNIQUE REFERENCES instance_domains(id) ON DELETE SET NULL;

-- The domains kept for pages, for everybody who may put one there: only administrators read `instance_domains`. Of a page somebody
-- else has there, only that there is one.
CREATE FUNCTION app_page_domains() RETURNS TABLE (id uuid, domain text, reached boolean, page_id uuid, taken boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT d.id, d.domain, d.status = 'verified',
           CASE WHEN w.user_id = app_user() THEN w.page_id END,
           w.page_id IS NOT NULL
      FROM instance_domains d
      LEFT JOIN public_pages w ON w.domain_id = d.id
     WHERE d.for_pages AND d.tenant_id = app_tenant()
$$;
REVOKE ALL ON FUNCTION app_page_domains() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_page_domains() TO bragnan_app;

-- Whether a page is there, for the administrators who read the domains.
CREATE FUNCTION app_domain_has_page(p_domain uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT EXISTS (SELECT 1 FROM public_pages w WHERE w.domain_id = p_domain AND w.tenant_id = app_tenant())
$$;
REVOKE ALL ON FUNCTION app_domain_has_page(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_domain_has_page(uuid) TO bragnan_app;

-- A page only goes to a domain kept for pages, whoever asks.
DROP POLICY public_pages_own ON public_pages;
CREATE POLICY public_pages_own ON public_pages FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND (domain_id IS NULL OR domain_id IN (SELECT d.id FROM app_page_domains() d)));

-- A domain no longer kept for pages lets go of the one it opened, and its owner is told as it changes.
CREATE FUNCTION instance_domains_let_go() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    UPDATE public_pages SET domain_id = NULL, updated_at = now() WHERE domain_id = NEW.id;
    RETURN NULL;
END $$;
CREATE TRIGGER instance_domains_let_go AFTER UPDATE OF for_pages ON instance_domains FOR EACH ROW
    WHEN (OLD.for_pages AND NOT NEW.for_pages) EXECUTE FUNCTION instance_domains_let_go();
