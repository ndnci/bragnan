# Cloud contracts

Contracts between this repository and a hosted service. The hosted service,
[Bragnan Cloud](https://www.bragnan.com), is a control plane kept in a private repository, plus the
agents that run instances. Nothing in Bragnan calls these
APIs, and self-hosting never needs them. [ADR-0035](../../docs/architecture/adr/0035-cloud-contracts.md)
explains the decisions; ADR-0008 the boundary.

| Contract | Files (`v1/`) | Implemented by | Called by |
|---|---|---|---|
| Instance directory: where a person's instances are, and the key that proves each | `directory.schema.json`, `directory.openapi.json` | the optional official account | the phone and browser apps |
| Data plane: run one customer's instance with the requested isolation | `data-plane.schema.json`, `data-plane.openapi.json` | the agent on each host | the control plane |
| Usage reports: model usage per day and model, without names | `metering.schema.json` | the data plane, from the instance's statistics export | read by the control plane |

Payloads are JSON Schema 2020-12 (`$defs`). Calls are OpenAPI 3.1 and reference the schemas.
`v1/examples/valid` and `v1/examples/invalid` hold examples named
`<schema>.<Definition>.<label>.json`; each must pass or fail as its folder says.

## Rules

- **Additive within v1.** A new optional field, operation or enum value only. Anything else is
  `v2/`, kept beside v1 until both sides have moved.
- **Strict objects.** No content, no secret values and no instance keys ever cross these
  contracts. Every object refuses unknown fields, so a leak fails validation.
- **Each side tests its own.** `crates/api/tests/cloud_contracts.rs` holds Bragnan to the contracts
  (`cargo test -p bragnan-api --test cloud_contracts`). The private repository runs the same
  documents against its implementation.
