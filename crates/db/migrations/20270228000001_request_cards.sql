-- The cards of requests beside the sphere (ADR-0094): which answers were seen, and which cards the
-- person put away. A card leaves the screen, never the history.
ALTER TABLE runs
    ADD COLUMN seen_at     timestamptz,
    ADD COLUMN put_away_at timestamptz;

-- What was answered before this version was read where it was answered.
UPDATE runs SET seen_at = finished_at WHERE finished_at IS NOT NULL;

-- The requests of one topic, for its card and for going from one to the next.
CREATE INDEX runs_context_idx ON runs (context_id, created_at) WHERE context_id IS NOT NULL;
