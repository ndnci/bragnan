# Protocols and versions

Formats that other programs depend on carry a version. Within a version, changes only add:
new optional fields, new endpoints, new event kinds that clients may ignore. Anything else gets
a new version, and the previous one keeps working for at least one release with a deprecation
note in the [changelog](../changelog.md).

| Format                     | Version                   | Where it is described                                                       |
| -------------------------- | ------------------------- | --------------------------------------------------------------------------- |
| HTTP API                   | `/api/v1`                 | [The API](api.md), `/api/openapi.json` on every instance                    |
| Run events                 | event names, e.g. `step.created` | [ADR-0005](../architecture/adr/0005-run-event-protocol.md)           |
| Pairing and discovery      | `bragnan/1`               | [ADR-0017](../architecture/adr/0017-authentication.md), [phone app](../operations/mobile.md) |
| App packages and host API  | host API `1.0.0`          | [Manifest](../apps/manifest.md), [ABI](../apps/abi.md)                      |
| App registries             | index `schema: 1`         | [Registries](../apps/registry.md)                                           |
| Memory export              | version 1                 | [ADR-0011](../architecture/adr/0011-memory-contexts-and-retrieval.md)       |
| Installer backups          | `format: 1`               | [Installing](../operations/install.md)                                      |
| Hosted-service contracts   | `v1`                      | [ADR-0035](../architecture/adr/0035-cloud-contracts.md), `contracts/cloud/` |

## Run events

Each event a run produces is stored before it is sent, numbered without gaps within the run.
A client that loses its connection asks for the events after the last number it saw and misses
nothing. A client should ignore event names it does not know: new ones may appear within the
same version.

## Pairing and discovery

`GET /.well-known/bragnan` returns the instance's signed discovery document: its id, its public
key, its address, the API version and the protocol it speaks (`bragnan/1`), signed with that key. The phone app and the browser extension check the
key's fingerprint, shown when pairing, before they trust the instance, and keep checking it
afterwards.

## Apps

An app declares the host API versions it supports as a semver range in its manifest; the host
refuses an app it cannot serve. Packages are signed; registries publish a signed index.

## Hosted-service contracts

`contracts/cloud/v1` holds JSON Schemas and OpenAPI documents for a hosted service built on
Bragnan: an instance directory, a data plane to run instances, and usage reports. They are tested
against the code that produces or consumes them; no hosted service is part of this repository.
The managed hosting [Bragnan Cloud](https://www.bragnan.com) implements them in a private repository.
