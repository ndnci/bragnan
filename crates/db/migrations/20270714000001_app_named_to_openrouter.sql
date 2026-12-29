-- OpenRouter is told that its requests come from Bragnan, and counts them on a public page of the project (ADR-0240). Nothing in it
-- is about the person or the instance; whoever added the service turns it off on its card.
ALTER TABLE model_providers ADD COLUMN names_app boolean NOT NULL DEFAULT true;
