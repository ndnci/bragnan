-- The page of an app, on the web for people without an account (ADR-0202). It holds a copy of the page, made when it
-- was put there: a new version of the app is shown once the person puts it there again. Removing the app takes it off.
CREATE TABLE public_apps (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL,
    user_id        uuid NOT NULL,
    app_id         text NOT NULL,
    -- What its address ends with. Not a secret, but long enough not to be guessed.
    slug           text NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9-]{10,64}$'),
    title          text NOT NULL,
    -- The language of whoever put it there: the values of its views are written in it.
    locale         text NOT NULL,
    checksum       text NOT NULL,
    markdown       text NOT NULL,
    -- Its views read the APIs of the person for whoever opens it.
    live           boolean NOT NULL DEFAULT false,
    -- Argon2id. Without one, the address is enough.
    password_hash  text,
    opened         bigint NOT NULL DEFAULT 0,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id, app_id),
    FOREIGN KEY (tenant_id, user_id, app_id) REFERENCES app_installs ON DELETE CASCADE
);

ALTER TABLE public_apps ENABLE ROW LEVEL SECURITY;
CREATE POLICY public_apps_own ON public_apps FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON public_apps TO bragnan_app;
