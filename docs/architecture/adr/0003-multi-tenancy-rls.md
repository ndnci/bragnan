# ADR-0003 — Multi-tenancy with tenant/workspace keys and Row-Level Security

Status: Accepted · Date: 2026-12-04

## Context
One instance hosts several people (family, team) and potentially several tenants (hosted offers).
A single missing `WHERE` clause must not leak data between users.

## Decision
- Hierarchy: `tenant` → `workspace` (personal | family | team) → memberships (owner/admin/member/viewer).
  Every user gets a private personal workspace. Private objects carry `owner_user_id` in addition to the workspace.
- Every tenant-scoped table has `tenant_id` (and `workspace_id` where relevant) with foreign keys.
- RLS is enabled on every tenant table. Migrations and explicit system paths use the owner role `bragnan_owner`.
  Every request transaction executes `SET LOCAL ROLE bragnan_app` (NOLOGIN, NOBYPASSRLS, owns nothing),
  so policies apply even though the pool connects as the owner. (Amended before first implementation:
  `FORCE ROW LEVEL SECURITY` is not used because system paths legitimately act as owner.)
- Identity is set per transaction with `set_config('app.tenant_id', $1, true)` and `app.user_id`.
  Workspace membership is resolved by the `SECURITY DEFINER` functions `app_workspaces()` and
  `app_workspace_role(ws)`. Missing settings evaluate to NULL and therefore deny.
- System jobs that must cross tenants (migrations, global maintenance) use the owner role through an explicitly
  named code path that is audited; request handlers cannot reach it.
- Cache keys, object storage paths, search indexes and SSE channels are all prefixed by tenant and scoped by user.

## Consequences
- Every query path must run inside `db::scoped(...)`. Integration tests assert cross-tenant denial for each table.
