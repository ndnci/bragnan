-- The program a tool step ran (run_code), shown in Activity so the person can read it and turn it
-- into an app. Written by the model, which never sees secrets; at most 64 KiB of source.
ALTER TABLE run_steps
    ADD COLUMN code jsonb CHECK (code IS NULL OR octet_length(code::text) <= 1000000);
