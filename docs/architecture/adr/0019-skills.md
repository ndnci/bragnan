# ADR-0019: Skills — reviewed procedures, not code

Status: Accepted, amended by [ADR-0053](0053-skill-folders.md) (skill folders) and [ADR-0095](0095-learning-loop.md) (what the assistant learns) · Date: 2026-12-09

## Context
People repeat procedures with their agent ("my Friday review", "how I file a receipt"). Writing
them once, sharing them as files and letting the agent propose them saves time. A procedure is not
an app: it runs no code. But its text steers the agent, so a file from elsewhere, or a procedure
the agent wrote itself, could carry instructions the person never meant to give.

## Decision
- A **skill** is text: a name (`lowercase-with-hyphens`), a one-sentence description of when it
  applies, Markdown steps (at most 20,000 characters) and the names of the tools it expects to use.
  It never runs code and never grants a permission: every tool call still goes through the
  person's policies and approvals (ADR-0009).
- Skills are **per person** (`skills`, row-level security), unique by name.
- **Who wrote it decides its first status.** Written by the person: active. Proposed by the agent
  (`save_skill`, with the run as provenance) or imported from a file: `review`. The agent can only
  read active skills, so nothing it wrote and nothing from outside steers it before the person
  approved it. Editing a skill is a new version and counts as the person's review. Approvals are
  audited.
- **Format**: the common `SKILL.md` shape: a front matter with `name` and `description`, plus
  optional `tools` (or `allowed-tools`), `author`, `url`, `license` and `version`, then the steps.
  Only a small, flat front matter is read; unknown keys are ignored. Imports keep the file name,
  SHA-256 and those fields as provenance; exports write them back.
- During review, tools the instance does not have are shown, so a procedure that cannot work is
  visible before approval.
- In a run, the cacheable part of the prompt lists active skills (at most 40, names and
  descriptions); the agent loads one with `use_skill`. Its text is returned as a procedure the
  person approved.
- Skills and the agent's proposals refuse text that looks like a secret.

## Consequences
- Sharing procedures is a file away (export, send, import), with review on arrival.
- An approved skill is trusted like the person's own words: review is the safety net, not a
  sandbox. Policies still bound what any skill can make the agent do.
