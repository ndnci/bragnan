# ADR-0035: Cloud contracts and the hosted reference architecture

Status: Accepted, amended by [ADR-0055](0055-imports-from-other-agents.md) (`createImportLink`, additive) and [ADR-0057](0057-imports-over-ssh.md) (its optional `method` and `ssh_url`, additive) · Date: 2026-12-10

## Context
ADR-0008 keeps the commercial cloud out of this repository. Accounts, billing, provisioning and
the hosted directory live in a private repository. This repository holds only the contracts
between the two and tests against them.

The specification asks for three things:
- **A control plane distinct from the data plane.** Physical hosts are shared, but each customer's
  workloads are separated. A VPS per person must not be required.
- **gVisor or Firecracker microVMs** when KVM is available and the threat needs it. Never a single
  process that runs arbitrary code for every tenant.
- **No cloud dependency.** Self-hosting and direct pairing must never need the cloud.

This ADR fixes the contracts and the reference architecture. It does not announce or implement a
commercial service.

## Decision

### Three contracts, versioned under `contracts/cloud/v1`

| Contract | Between | Documents |
|---|---|---|
| Instance directory | the phone and browser apps ↔ the optional official account | `directory.schema.json`, `directory.openapi.json` |
| Data plane | the control plane → the agent that runs instances on a host | `data-plane.schema.json`, `data-plane.openapi.json` |
| Usage reports | a hosted instance's data plane → the control plane | `metering.schema.json` |

JSON Schema 2020-12 for the payloads, OpenAPI 3.1 for the calls. `examples/valid` and
`examples/invalid` show what each accepts and refuses.

Versioning:
- **Within v1, changes are additive.** A new optional field, a new operation, a new enum value
  that old readers can ignore. Everything else is v2, in a directory of its own, kept beside v1
  until both sides have moved.
- **Strict objects.** Every object is `additionalProperties: false`, so a field this side does
  not know is an error, not a silent leak.

### The instance directory holds where and which key, nothing else
An entry is the instance's URL, its ID, its identity public key and that key's fingerprint,
exactly as the signed discovery document gives them, plus a label. It is a hint, never trusted
on its own. A client fetches `/.well-known/bragnan` from the address and checks the signed
document against the entry's fingerprint, as when pairing by hand (B-013). A directory that
swapped a key, or an instance that changed hands, is refused. Direct pairing never consults the
directory.

### The data plane: one customer's instance, isolated, driven by declared specs
The control plane applies an `InstanceSpec` (idempotent `PUT`) and follows the returned operation.

- **Isolation.** On a `shared_host`, the instance runs in gVisor or in a Firecracker microVM. Plain
  containers (`runc`) are accepted only on a `dedicated_vm`, the premium dedicated server. The
  code sandbox's runs use gVisor or Firecracker in every case. An agent that cannot honour the
  requested runtime (Firecracker without KVM) refuses the spec; it never falls back to a weaker
  one.
- **One instance, one customer.** Each instance has its own containers, network, volumes,
  database and keys. Tenancy inside an instance stays the product's own: RLS with non-bypass
  roles (ADR-0003). Hosts are shared; processes, networks, credentials and volumes are not.
- **Settings are an allow-list.** The control plane may set the public URL, quotas, limits, mail
  and single sign-on (with who the instance is for and whether its provider creates accounts,
  ADR-0051), a model provider it supplies (ADR-0050), and a few others. It may not set
  the database, the key files, the mode or private-network exceptions. Secrets are references to the data plane's secret store, mounted
  as `*_FILE` settings. Their values never cross this API.
- **Images by digest.** Images are pinned by digest. Upgrades take a backup first by default.
- **Backups are always encrypted** with age, for recipients the spec names. Deletion is refused
  without a backup made after the last change, unless the customer asked for erasure.
- **Health comes from the instance's own probes.** `/readyz` gives the database and migrations,
  `/healthz` that the instance is live. Resource use comes from the runtime.

The agent is reached over mutual TLS, with a client certificate from the data plane's own CA. The
control plane never holds an instance's vault key or its identity key. It cannot read content.

### Usage reports: aggregated, without names
Billing needs model usage, not people. The data plane reads the instance's statistics export
(`GET /api/v1/stats/export?format=json&everyone=true`) with an administrator's read-only API token.
It sums the rows per day and model and drops every name: person, workspace, agent and provider
label. The report says whether the instance runs on the customer's own keys (`byok`) or on
prepaid `credits`.

### Reference architecture (not implemented here)
- **Control plane:** accounts, billing, directory, scheduling; in the private repository.
- **Data plane:** per region, hosts with an agent implementing `data-plane.openapi.json`, a TLS
  proxy per host, a secret store, and encrypted backup storage.
- **Placement:** many instances per host, packed by declared resources. Dedicated VMs are
  available as a plan.
- **Providers:** server providers (OVH, Hostinger, others) sit behind adapters in the private
  repository; so does Stripe billing.

### Contract tests here
`crates/api/tests/cloud_contracts.rs` checks:
- **Documents.** Every schema compiles, every OpenAPI reference resolves, operation IDs are unique,
  and each example passes or fails as its folder says.
- **Directory.** An entry made from the real discovery document fits the schema. The real
  verification accepts it, and refuses a swapped fingerprint.
- **Settings.** Every setting the control plane may set is one Bragnan reads, and none is a secret
  or the database. The example spec's settings make a configuration the real parser accepts in
  production.
- **Health.** The real readiness probe maps onto the data plane's `Health`.
- **Usage.** A report built from the real statistics export fits the schema. It carries no name
  present in the export, and the schema refuses a record that keeps one.

The private control plane runs the same documents against its own implementation.

## Consequences
- The product never depends on the cloud. No code here calls these APIs, and nothing reads the
  contracts at run time.
- A change to the discovery document, the readiness probe, the statistics export or a setting's
  name breaks a test here before it breaks the hosted service.
- Hosting is possible without a VPS per person, while the isolation of shared hosts relies on
  gVisor or Firecracker rather than on containers alone.

## Not in this decision
- Any commercial implementation: billing, provisioning adapters, the directory service, the agent.
- Pricing, plans, regions, service levels.
- Moving an instance between self-hosting and hosting. Backup and restore (D-002) already carry
  the data; the steps will come with the service.
