-- What was decided or seen elsewhere is read by itself in the inbox, unless the person turns it off.
ALTER TABLE notification_settings ADD COLUMN follow boolean NOT NULL DEFAULT true;
