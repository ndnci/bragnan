-- Administrators choose the instance's memory search (Settings → Memory). The application
-- role never had the right to write these columns, so saving was always refused.
CREATE FUNCTION set_embedding_settings(p_mode text, p_provider uuid, p_model text, p_allow_remote boolean)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change memory search' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET embedding_mode = p_mode, embedding_provider_id = p_provider, embedding_model = p_model,
           embedding_allow_remote = p_allow_remote, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_embedding_settings(text, uuid, text, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_embedding_settings(text, uuid, text, boolean) TO bragnan_app;
