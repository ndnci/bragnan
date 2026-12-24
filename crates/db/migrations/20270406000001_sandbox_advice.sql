-- What the sandbox recommended when an administrator last heard of it, for the limits they set by hand
-- (ADR-0133): when the server changes, they are told once that the recommendation did too.
ALTER TABLE instance_settings ADD COLUMN sandbox_advice jsonb NOT NULL DEFAULT '{}';
