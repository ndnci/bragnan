-- What is said in a recording, written down (ADR-0167).

-- One for each person and content of a file: a recording moved or copied is not written down twice. It is filled part
-- by part, so that a long one goes on where it stopped, and nothing is paid twice.
CREATE TABLE transcripts (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    sha256      text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    seconds     integer NOT NULL CHECK (seconds >= 0),
    -- Where it is cut, at silences: [[from, to], …] in seconds. Parts where nothing is heard are left out.
    parts       jsonb NOT NULL CHECK (jsonb_typeof(parts) = 'array'),
    -- How many of them are written down.
    done        integer NOT NULL DEFAULT 0 CHECK (done >= 0),
    -- What was said: [{"at": seconds, "text": "…"}, …].
    lines       jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(lines) = 'array'),
    -- What wrote it down, for people to read.
    engine      text CHECK (char_length(engine) <= 300),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, sha256)
);
CREATE INDEX transcripts_sha256_idx ON transcripts (sha256);

ALTER TABLE transcripts ENABLE ROW LEVEL SECURITY;
CREATE POLICY transcripts_own ON transcripts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON transcripts TO bragnan_app;

-- The words go with the sound: once no file has this content, its transcripts are erased.
CREATE FUNCTION transcripts_leave_with_the_file() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    DELETE FROM transcripts t
     WHERE t.sha256 = OLD.sha256 AND t.tenant_id = OLD.tenant_id
       AND NOT EXISTS (SELECT 1 FROM file_versions v
                        WHERE v.sha256 = OLD.sha256 AND v.tenant_id = OLD.tenant_id);
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION transcripts_leave_with_the_file() FROM PUBLIC;
CREATE TRIGGER transcripts_leave_with_the_file AFTER DELETE ON file_versions
    FOR EACH ROW EXECUTE FUNCTION transcripts_leave_with_the_file();
