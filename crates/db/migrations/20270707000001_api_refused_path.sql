-- Where an API last refused the key of a connection, as a path it was read at: "Check" reads it again, since the
-- address of an API often answers whatever the key is.
ALTER TABLE api_connections ADD COLUMN refused_path text CHECK (length(refused_path) <= 500);
