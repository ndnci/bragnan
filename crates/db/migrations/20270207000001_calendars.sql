-- Calendars (ADR-0071): a person's own calendar in Bragnan and the accounts they connect
-- (Google Calendar, Outlook through Microsoft Graph, CalDAV servers, ICS links), their calendars
-- and events. Everything belongs to one person: other members of a workspace, administrators
-- included, never see it (row-level security on tenant, workspace and user).

-- OAuth connections and sign-ins can be for calendars.
ALTER TABLE oauth_connections DROP CONSTRAINT oauth_connections_purpose_check,
    ADD CONSTRAINT oauth_connections_purpose_check CHECK (purpose IN ('mail', 'mcp', 'model', 'calendar'));
ALTER TABLE oauth_attempts DROP CONSTRAINT oauth_attempts_purpose_check,
    ADD CONSTRAINT oauth_attempts_purpose_check CHECK (purpose IN ('mail', 'mcp', 'model', 'calendar'));

CREATE TABLE calendar_accounts (
    id                  uuid PRIMARY KEY,
    tenant_id           uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id        uuid NOT NULL,
    user_id             uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind                text NOT NULL CHECK (kind IN ('local', 'google', 'microsoft', 'caldav', 'ics')),
    label               text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    -- CalDAV: the address the person gave, and their user name. ICS addresses are sealed instead
    -- (they often carry a private token).
    url                 text CHECK (char_length(url) <= 2000),
    username            text CHECK (char_length(username) <= 254),
    -- {password} or {url}, envelope-encrypted (purpose calendar.secret).
    key_version         integer,
    wrapped_dek         bytea,
    ciphertext          bytea,
    -- Google and Microsoft: the sign-in at the service (its tokens stay there).
    oauth_connection_id uuid REFERENCES oauth_connections(id) ON DELETE SET NULL,
    -- ok, or the last sync's problem as a code (auth_failed, unreachable, needs_sign_in...).
    status              text NOT NULL DEFAULT 'ok' CHECK (char_length(status) <= 40),
    synced_at           timestamptz,
    -- When the worker syncs it next; failures push it back (backoff).
    next_sync_at        timestamptz NOT NULL DEFAULT now(),
    failures            integer NOT NULL DEFAULT 0,
    -- A sync is running until then (the worker and a person's "sync now" never run together).
    syncing_until       timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT calendar_accounts_secret_check CHECK (
        (ciphertext IS NULL) = (key_version IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL)),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX calendar_accounts_user_idx ON calendar_accounts (tenant_id, user_id);
CREATE INDEX calendar_accounts_due_idx ON calendar_accounts (next_sync_at) WHERE kind <> 'local';
-- One calendar of their own per person.
CREATE UNIQUE INDEX calendar_accounts_local_idx ON calendar_accounts (tenant_id, user_id) WHERE kind = 'local';

CREATE TABLE calendar_calendars (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    account_id    uuid NOT NULL REFERENCES calendar_accounts(id) ON DELETE CASCADE,
    -- The service's id (a CalDAV href, Google or Graph id; the address's hash for ICS).
    remote_id     text NOT NULL CHECK (char_length(remote_id) BETWEEN 1 AND 2000),
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    color         text CHECK (color ~ '^#[0-9a-f]{6}$'),
    writable      boolean NOT NULL DEFAULT false,
    -- The person chose to see it (and its events reach the agent).
    shown         boolean NOT NULL DEFAULT true,
    is_primary    boolean NOT NULL DEFAULT false,
    time_zone     text CHECK (char_length(time_zone) <= 80),
    -- Where the last sync stopped: a Google sync token, a Graph delta link, a CalDAV sync token
    -- or CTag, an ICS ETag. NULL: the next sync reads everything.
    sync_state    text CHECK (char_length(sync_state) <= 4000),
    -- Graph: the range its delta link covers.
    window_start  timestamptz,
    window_end    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (account_id, remote_id),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX calendar_calendars_user_idx ON calendar_calendars (tenant_id, user_id);

CREATE TABLE calendar_events (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL,
    user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    calendar_id    uuid NOT NULL REFERENCES calendar_calendars(id) ON DELETE CASCADE,
    remote_id      text NOT NULL CHECK (char_length(remote_id) BETWEEN 1 AND 2100),
    -- The CalDAV resource holding it (a series and its overrides share one).
    resource       text CHECK (char_length(resource) <= 2000),
    uid            text CHECK (char_length(uid) <= 500),
    etag           text CHECK (char_length(etag) <= 500),
    title          text NOT NULL DEFAULT '' CHECK (char_length(title) <= 300),
    description    text CHECK (char_length(description) <= 8000),
    location       text CHECK (char_length(location) <= 500),
    all_day        boolean NOT NULL DEFAULT false,
    -- Instants in UTC; an all-day event's days are also kept as dates (the end day excluded).
    starts_at      timestamptz NOT NULL,
    ends_at        timestamptz NOT NULL,
    start_date     date,
    end_date       date,
    -- The IANA zone it was written in: its recurrence follows that wall clock.
    time_zone      text CHECK (char_length(time_zone) <= 80),
    rrule          text CHECK (char_length(rrule) <= 1000),
    rdates         timestamptz[] NOT NULL DEFAULT '{}' CHECK (cardinality(rdates) <= 1000),
    exdates        timestamptz[] NOT NULL DEFAULT '{}' CHECK (cardinality(exdates) <= 1000),
    -- An override: the start of the occurrence of the series (same uid) it replaces.
    recurrence_id  timestamptz,
    -- The last occurrence of a series (NULL: it never ends), for range queries.
    repeats_until  timestamptz,
    status         text NOT NULL DEFAULT 'confirmed' CHECK (status IN ('confirmed', 'tentative', 'cancelled')),
    -- The whole CalDAV resource, kept to change it without losing what Bragnan does not show.
    raw            text CHECK (octet_length(raw) <= 262144),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (calendar_id, remote_id),
    CHECK (ends_at >= starts_at),
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX calendar_events_range_idx ON calendar_events (calendar_id, starts_at, ends_at);
CREATE INDEX calendar_events_series_idx ON calendar_events (calendar_id, starts_at) WHERE rrule IS NOT NULL;
CREATE INDEX calendar_events_uid_idx ON calendar_events (calendar_id, uid);
CREATE INDEX calendar_events_resource_idx ON calendar_events (calendar_id, resource);

ALTER TABLE calendar_accounts ENABLE ROW LEVEL SECURITY;
CREATE POLICY calendar_accounts_own ON calendar_accounts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()))
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
GRANT SELECT, INSERT, UPDATE, DELETE ON calendar_accounts TO bragnan_app;

ALTER TABLE calendar_calendars ENABLE ROW LEVEL SECURITY;
CREATE POLICY calendar_calendars_own ON calendar_calendars FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()))
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
GRANT SELECT, INSERT, UPDATE, DELETE ON calendar_calendars TO bragnan_app;

ALTER TABLE calendar_events ENABLE ROW LEVEL SECURITY;
CREATE POLICY calendar_events_own ON calendar_events FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()))
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user() AND workspace_id = ANY (app_workspaces()));
GRANT SELECT, INSERT, UPDATE, DELETE ON calendar_events TO bragnan_app;
