-- What Bragnan would do itself instead of the services the old assistant used (ADR-0239): proposed before the import, ticked by
-- the person, and what became of each.
ALTER TABLE agent_imports
    ADD COLUMN proposals jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(proposals) = 'array');
