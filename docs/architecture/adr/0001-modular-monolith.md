# ADR-0001 — Modular monolith in Rust with independent workers

Status: Accepted · Date: 2026-12-04

## Context
Bragnan must be self-hostable on modest hardware (single VPS, home server, ARM64 boards) while supporting
durable background work (agent runs, ingestion, embeddings, automations). Microservices add operational
cost (service discovery, distributed transactions) that self-hosters should not pay.

## Decision
- One Rust Cargo workspace. Domain logic is split into library crates with explicit dependencies
  (`core`, `db`, `queue`, `identity`, then `agent-core`, `memory`, `vault`, `storage`, `providers`, `tools`,
  `channels`, `plugin-runtime`, `sandbox`, ...). Crates are introduced when their code lands, not as empty shells.
- Two binaries share these crates: `bragnan-api` (HTTP/SSE) and `bragnan-worker` (jobs + scheduler).
  They can run in one container for small installs or be scaled separately.
- Out-of-process services only where isolation or runtime demands it: `services/browser` (Node/Playwright),
  voice models, sandboxed code execution.
- Frontends (web, mobile, extension) talk only to the Rust API through a TypeScript SDK generated from OpenAPI.
  No business logic is duplicated in Next.js.

## Consequences
- Crate boundaries keep incremental compile times reasonable; crates must not form cycles.
- Scaling = more worker replicas; the queue (ADR-0002) makes that safe.
