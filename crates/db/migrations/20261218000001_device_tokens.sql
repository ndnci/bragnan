-- Device tokens (B-011): paired clients (mobile, extension, CLI) get a short-lived access token and
-- a single-use refresh token. Presenting a refresh token twice revokes the whole session.

-- NULL for web sessions (cookie lifetime is `expires_at`); for devices, when the access token ends.
ALTER TABLE sessions ADD COLUMN access_expires_at timestamptz;

CREATE TABLE session_refresh_tokens (
    id          uuid PRIMARY KEY,
    session_id  uuid NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    token_hash  bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    used_at     timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX session_refresh_tokens_session_idx ON session_refresh_tokens (session_id);
ALTER TABLE session_refresh_tokens ENABLE ROW LEVEL SECURITY;
-- No policy for bragnan_app: only the system path (before an identity exists) reads it.
