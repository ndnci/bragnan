# ADR-0003 — Multi-tenancy with tenant/workspace keys and Row-Level Security

Status: Accepted · Date: 2026-12-04

## Context
One instance hosts several people (family, team) and potentially several tenants (hosted offers).
A single missing `WHERE` clause must not leak data between users.

## Decision
- Hierarchy: `tenant` → `workspace` (personal | family | team) → memberships (owner/admin/member/viewer).
  Every user gets a private personal workspace. Private objects carry `owner_user_id` in addition to the workspace.
- Every tenant-scoped table has `tenant_id` (and `workspace_id` where relevant) with foreign keys.
- RLS is enabled **and forced** on tenant tables. The application connects as `bragnan_app`
  (NOSUPERUSER, NOBYPASSRLS, not table owner). Migrations run as the owner role `bragnan_owner`.
- Identity is set per transaction with `SELECT set_config('app.tenant_id', $1, true)`, `app.user_id`,
  and `app.workspace_ids` (the set of workspaces the user belongs to). Policies compare against these settings.
  Missing settings evaluate to NULL and therefore deny.
- System jobs that must cross tenants (migrations, global maintenance) use the owner role through an explicitly
  named code path that is audited; request handlers cannot reach it.
- Cache keys, object storage paths, search indexes and SSE channels are all prefixed by tenant and scoped by user.

## Consequences
- Every query path must run inside `db::scoped(...)`. Integration tests assert cross-tenant denial for each table.
