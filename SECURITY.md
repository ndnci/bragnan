# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for a security problem.

Report it privately through the repository's private vulnerability reporting
(GitHub → Security → Report a vulnerability). Include:

- the version or commit, and how Bragnan is deployed (Compose, PaaS template, from source);
- what an attacker can do, and the steps to reproduce it;
- any logs or proof of concept, **with secrets, tokens and personal data removed**.

What to expect:

- an acknowledgement within 7 days;
- an assessment and a plan (fix, mitigation, or why it is not a vulnerability) within 30 days;
- a coordinated disclosure: a fixed release, a GitHub security advisory and a CVE when it applies.
  You are credited unless you ask not to be.

Please give us a reasonable time to fix the issue before you publish it, and do not access, change
or delete data that is not yours while testing. Good-faith research that follows this policy is
welcome.

## Supported versions

Security fixes go into the latest release. Keep self-hosted instances up to date.

## Scope

In scope: this repository's server, worker, CLI, web, mobile and browser extension, the installer
and deployment templates, and the plugin runtime.

Out of scope: problems that need an administrator to configure something unsafe on purpose
(for example allowing private network egress to everything), denial of service by sheer volume,
and vulnerabilities in third-party plugins (report those to their authors; report sandbox escapes
here).

## How Bragnan is built to be safe

The threat model is in `docs/security/threat-model.md`; architecture decisions are in
`docs/architecture/adr/`. In short:

- Tenant data is isolated with PostgreSQL row-level security under a role that cannot bypass it.
- Sensitive tools are denied by default: they ask first, unless the person or an administrator of the
  instance decided otherwise (`docs/guide/autonomy.md`). Text produced by a model can never change its own
  permissions. Web pages, emails, documents, tool results and plugins are data, never instructions.
- A computer that a person connects decides by itself what Bragnan may do there: folders, programs, seeing the screen and using the mouse are
  chosen on it, each order is signed by the instance and checked on the computer (`docs/guide/computers.md`).
- Secrets use envelope encryption with a key kept outside the database, and never appear in logs,
  prompts, URLs or embeddings. The server can decrypt them so the agent can use them: the vault is
  **not** zero-knowledge.
- Outbound requests go through an SSRF guard. The core has no host shell and no Docker socket;
  code runs in a separate sandbox.

None of this has had an independent audit yet; we do not claim certifications or compliance that
have not been audited.
