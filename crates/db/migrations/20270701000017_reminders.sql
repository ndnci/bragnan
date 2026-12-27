-- What waits for a decision is said again, a few times (ADR-0224).

ALTER TABLE notifications
    -- When it is said again; none: it was decided, said often enough, or the person wants no reminder of it.
    ADD COLUMN next_reminder_at timestamptz,
    -- How many times it was.
    ADD COLUMN reminders smallint NOT NULL DEFAULT 0 CHECK (reminders >= 0),
    -- What it waited for was decided, wherever that happened: it is never said again.
    ADD COLUMN settled boolean NOT NULL DEFAULT false;
CREATE INDEX notifications_reminder_idx ON notifications (next_reminder_at) WHERE next_reminder_at IS NOT NULL;
GRANT UPDATE (next_reminder_at, reminders, settled) ON notifications TO bragnan_app;

ALTER TABLE notification_settings
    ADD COLUMN reminders boolean NOT NULL DEFAULT true,
    -- Minutes before the first one; the following ones wait longer and longer.
    ADD COLUMN reminder_first_min smallint NOT NULL DEFAULT 60
        CHECK (reminder_first_min IN (15, 30, 60, 120, 240)),
    ADD COLUMN reminder_count smallint NOT NULL DEFAULT 4 CHECK (reminder_count BETWEEN 1 AND 4);
