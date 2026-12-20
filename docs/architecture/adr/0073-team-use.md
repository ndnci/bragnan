# ADR-0073: Team use: shared documents, knowledge bases, deactivation and the audit log

Status: Accepted · Date: 2026-12-18

## Context
Bragnan already had shared spaces with roles and invitations (B-012), but a team could not use
them for documents: the **Share** switch of a document set a `shared` flag and left the document
in its owner's personal space, which no one else can read, so a shared document reached nobody.
A team also needs documents kept by its administrators for everyone (a handbook, prices,
procedures), most of them Word, Excel or PowerPoint files, and an instance administrator needs to
turn off the account of someone who left and to read what happened on the instance, without ever
reading a person's own data.

## Decision
- **Sharing moves the document to a space.** `POST /memory/sources/{id}/share` takes the space
  (`workspace_id`, required when the person belongs to more than one): the source, its chunks and
  embeddings move to that shared space, which row-level security already opens to its members.
  Un-sharing moves them back to the owner's personal space. Viewers cannot share into a space. A
  restrictive policy refuses a `shared` source in a personal space, and the migration un-shares
  the documents that were stuck there.
- **A knowledge base is a set of sources marked `knowledge`**, always shared, in a shared space.
  Its owners and administrators add and remove them (`/workspaces/{id}/knowledge`, enforced by
  policies on `sources`, not only by the handler); every member reads, downloads and searches
  them, and the assistant's search finds them with the person's other documents, cited as
  "knowledge base of *space*". Versions follow the file name within the space, not the uploader.
  A member cannot forget them from their own memory. Additions and removals are audited.
- **Word, Excel and PowerPoint (`.docx`, `.xlsx`, `.pptx`)** are read in the isolated extraction
  process with `zip` and `quick-xml` 0.41 (pinned; 0.42 changes the reader API). Limits: 10,000
  zip entries, 64 MiB unpacked per part and 256 MiB in all, counted while reading, so a lying zip
  header or a zip bomb stops at the limit. Only character references and the five predefined XML
  entities are expanded; declared entities are left as text. Headings become Markdown headings,
  table rows and sheet rows are joined with ` | `, each sheet and slide is a section. Legacy
  binary formats are refused.
- **Deactivation** is `admin_set_user_active`, a `SECURITY DEFINER` function that checks the
  caller is an instance administrator: it sets `disabled_at` and revokes the person's sessions,
  API tokens and file share links in the same transaction. Sign-in by every method, chat links,
  inbound email commands, automations and notifications already ignore disabled accounts. Data is
  kept; reactivation clears `disabled_at` and nothing else. An administrator cannot deactivate
  themselves, and the last active administrator stays active. (Who may do it, and to whom, is now
  said by roles: ADR-0096.)
- **The audit log is readable by instance administrators** (`GET /admin/audit`, a policy on
  `audit_log` for those whose role allows `audit`, ADR-0096), filtered by action, person, result and period and
  paged by id. Metadata is shown through an allowlist of keys that say how something was done
  (method, count, version, kind…), never what a person wrote or keeps. Each entry reads as a
  translated sentence; what it is about is named by `admin_audit_target_name`, a `SECURITY
  DEFINER` function for instance administrators that knows only names that are not private: an
  account's display name, a shared space's name, a knowledge base document's file name and the
  space of an invitation. An action the web app does not know is named by its area, never by
  its code.
- **Administrators get no route into a member's data.** Nothing above bypasses row-level
  security; a test calls every `GET` route of the OpenAPI description as an administrator with a
  member's ids and checks that none of the member's data comes back.

## Consequences
- Search joins the space's name to each shared citation; the prompt names where a passage comes
  from, and documents stay data, never instructions.
- Memory items (facts the assistant learned) stay personal: only documents are shared.
- Not done: SAML, SCIM provisioning, OCR, speaker notes and comments of Office files. The guide
  page `docs/guide/team.md` lists them.
- The licence stays Apache-2.0; there is no separate team edition.
