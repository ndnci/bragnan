# ADR-0008 — Boundary with the private commercial cloud

Status: Accepted · Date: 2026-12-04

## Decision
- The commercial control plane (billing, provisioning, hosted directory) lives in a separate private repository.
  This repository only contains versioned **integration contracts** (OpenAPI/JSON Schema under `contracts/cloud/`)
  and contract tests, and never requires the control plane to run.
- Direct pairing (mobile/extension ↔ self-hosted instance) is fully functional without any official account.
- An optional official account may store a *directory* of instances (URL + instance public key) — never agent content.
- The contracts and the reference architecture are fixed in ADR-0035.
- Reference hosted architecture: control plane separate from data plane; shared physical hosts but per-customer
  workload isolation (gVisor or Firecracker microVMs when KVM is available), isolated networks, credentials and volumes.
