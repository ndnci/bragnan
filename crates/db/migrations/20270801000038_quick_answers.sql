-- The person wants a quick answer to this request (ADR-0286). Switched at any time while it works.
ALTER TABLE runs ADD COLUMN fast boolean NOT NULL DEFAULT false;
