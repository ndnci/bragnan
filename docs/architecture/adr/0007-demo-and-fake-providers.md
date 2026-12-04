# ADR-0007 — Fake providers restricted to test and demo modes

Status: Accepted · Date: 2026-12-04

## Decision
- A deterministic fake LLM/embedding provider exists for tests and the public demo only.
- It is enabled only when `BRAGNAN_MODE` is `test` or `demo`; in `production` the registry refuses to register it
  and startup fails if configured. Demo data is explicitly labelled as fictional in the UI.
- `make seed-demo` refuses to run when `BRAGNAN_MODE=production` unless `FORCE_DEMO_IN_PRODUCTION=yes` is given.
