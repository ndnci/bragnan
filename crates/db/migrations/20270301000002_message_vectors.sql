-- Past messages are many: their vectors have an index of their own, so that they never push memories
-- and documents out of a search (ADR-0095).
DROP INDEX embeddings_hnsw_384;
CREATE INDEX embeddings_hnsw_384 ON embeddings USING hnsw ((embedding::vector(384)) vector_cosine_ops)
    WHERE dim = 384 AND target_kind IN ('chunk', 'memory', 'context');
CREATE INDEX embeddings_messages_hnsw_384 ON embeddings USING hnsw ((embedding::vector(384)) vector_cosine_ops)
    WHERE dim = 384 AND target_kind = 'message';
