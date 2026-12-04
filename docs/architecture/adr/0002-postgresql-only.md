# ADR-0002 — PostgreSQL as the only primary datastore; durable queue in PostgreSQL

Status: Accepted · Date: 2026-12-04

## Context
We need relational data, full-text search, vector search, a graph, and a durable job queue.
Each extra datastore (Redis, Neo4j, a vector DB, a broker) increases install size, backup complexity and failure modes.

## Decision
- PostgreSQL (>= 16) with the `pgvector` extension is the single primary store. Image: `pgvector/pgvector:pg17`.
- Full-text search: PostgreSQL `tsvector` with per-language configurations (`simple` fallback).
- Vectors: pgvector, cosine distance, HNSW index when the measured corpus size justifies it, exact search otherwise.
- Graph: entity/relation tables + recursive CTEs (no Neo4j).
- Queue: `jobs` table, workers claim with `FOR UPDATE SKIP LOCKED`, time-bounded leases renewed by heartbeat,
  bounded exponential retries with jitter, dead-letter state, idempotency keys (unique per tenant+queue),
  priorities, and a transactional outbox for side effects that must follow a commit.
- Redis is not required. It may be added later only if a measured need is documented in a new ADR.
- SQLite is used only for isolated App data, the mobile offline store and local tooling.

## Consequences
- Backups are `pg_dump` + object storage + keys. Queue throughput is bounded by PostgreSQL; that is acceptable
  for personal/team scale and will be measured in `evals/`.
