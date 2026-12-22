-- Filing requests under topics by themselves (ADR-0116).
-- What the person had on screen when they sent it, and whether they asked for a new topic: the router
-- weighs both, and neither decides alone.
ALTER TABLE runs ADD COLUMN near_context_id uuid REFERENCES contexts(id) ON DELETE SET NULL;
ALTER TABLE runs ADD COLUMN new_topic boolean NOT NULL DEFAULT false;
