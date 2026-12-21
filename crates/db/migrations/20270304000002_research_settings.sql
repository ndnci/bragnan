-- The services of research (ADR-0099) are connections, like the other services: the same as
-- `Unit::capability` in `bragnan_settings::catalog` (a test compares them).
CREATE OR REPLACE FUNCTION instance_option_capability(p_unit text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = public AS $$
    SELECT CASE
        WHEN p_unit IN ('google', 'microsoft', 'dropbox', 'telegram', 'whatsapp', 'mobile_push',
                        'web_search', 'papers') THEN 'connections'
        WHEN p_unit IN ('model_retries', 'model_failover', 'learning', 'request_limits', 'research') THEN 'models'
        ELSE 'server' END
$$;
