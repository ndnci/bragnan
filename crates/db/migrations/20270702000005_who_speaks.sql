-- Who speaks in a recording (ADR-0226): the print of each voice already heard, to know it again in the next part.
-- Forgotten once the recording, or the call, is written down.
ALTER TABLE transcripts ADD COLUMN voices jsonb CHECK (jsonb_typeof(voices) = 'array');
ALTER TABLE attended_calls ADD COLUMN voices jsonb CHECK (jsonb_typeof(voices) = 'array');
