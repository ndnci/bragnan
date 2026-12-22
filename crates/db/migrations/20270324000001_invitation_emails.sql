-- When Bragnan last sent this invitation by email (null: the link was only given to its sender).
-- A new link starts over: what was sent before it does not open anything any more.
ALTER TABLE invitations ADD COLUMN emailed_at timestamptz;
