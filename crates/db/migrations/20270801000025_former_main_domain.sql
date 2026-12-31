-- After another domain became the main one (ADR-0265): what still calls the former one, and what is left to change.

ALTER TABLE instance_domains
    -- It was the main domain until then.
    ADD COLUMN main_until timestamptz,
    -- An administrator said that everything was changed; a call that comes after opens the list again.
    ADD COLUMN settled_at timestamptz;

-- What called another domain than the main one, without what it said: a chat app, GitHub, a phone.
CREATE TABLE other_domain_calls (
    domain_id  uuid NOT NULL REFERENCES instance_domains(id) ON DELETE CASCADE,
    what       text NOT NULL CHECK (char_length(what) BETWEEN 1 AND 60),
    first_at   timestamptz NOT NULL DEFAULT now(),
    last_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (domain_id, what)
);
ALTER TABLE other_domain_calls ENABLE ROW LEVEL SECURITY;
-- Those who may see the domains.
CREATE POLICY other_domain_calls_seen ON other_domain_calls FOR SELECT TO bragnan_app
    USING (EXISTS (SELECT 1 FROM instance_domains d WHERE d.id = other_domain_calls.domain_id));
GRANT SELECT ON other_domain_calls TO bragnan_app;

-- The address GitHub was last given for its calls; Bragnan gives it the new one by itself.
ALTER TABLE github_apps ADD COLUMN hook_url text CHECK (char_length(hook_url) <= 400);
