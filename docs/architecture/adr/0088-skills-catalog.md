# ADR-0088: Skills that come with Bragnan, and a catalog to share them

Status: Accepted · Date: 2026-12-20

## Context
A skill (ADR-0019, ADR-0053) is a procedure the assistant follows. Until now each person started
with none and had to write one, import a file or accept one the assistant proposed. Nothing let a
person share a good one: the package format reserved `kind: skill` (ADR-0065) and refused it
everywhere.

## Decision

### Skills that come with Bragnan
- They are ordinary skill folders, in `skills/` of this repository, written for the tools Bragnan has
  and part of the binary. A test reads them all and checks that every tool they name exists.
- **Everyone gets them, active**, without asking: they grant nothing, and what they lead to goes
  through the same rules and approvals as any request.
- Each person owns their copy, and updates respect it:

  | Their copy | When Bragnan is updated |
  | ---------- | ----------------------- |
  | untouched | follows the new version |
  | changed | left as it is; the new version is offered, and replaces theirs only when they say so |
  | deleted, or turned off | stays so; a deleted one can be put back from the screen |
  | no longer shipped | stays, and says it is no longer updated |

- `skill_shipped` remembers what each person received and whether they changed it, `skill_sync` the
  digest of the set they are up to date with. The work is done when the person's skills are about to
  be read (a request, the Skills screen) and is one query once they are up to date: no job walks over
  every account of the instance after an update.
- Their steps are in English, for the model. Their names and descriptions are in the catalogs of every
  language, for people.

### Their place in the prompt
- The prompt used to list at most 40 active skills with their descriptions. Fifty-nine shipped ones
  would have filled it and hidden the person's own. Now the person's own skills are described (40 at
  most), and the shipped ones are only named, which costs a few hundred tokens: a name such as
  `meal-planner` says when it applies. `use_skill` on a name that does not exist answers with the
  close ones.

### The catalog
- The same catalog as for apps, with the same signed packages, attestations and reviewers (ADR-0065),
  and `kind=skill`. The package holds `SKILL.md`, the files of `references/` and `scripts/`, and a page
  that shows the whole procedure, so that people read what they are about to install.
- A skill package has **no** module, script for the app host, interface, tool, migration or permission:
  any of these makes it invalid. It needs no screenshot and no link. A skill is never installed as an
  app, nor an app as a skill.
- **Anyone may install one**, unlike apps: it adds no code to the instance. It arrives **waiting for
  review**, as an imported file does, and an update waits again. Its scripts run only in the sandbox,
  each run asked (ADR-0053). The administrators' blocks apply.
- **Publishing is for one's own skills**: one that came with Bragnan or from the catalog is refused.
  Who may publish and how much is the policy of apps (ADR-0077), counted together with them. The id is
  `skill.p<fingerprint of the person's key>.<name>`, so nobody publishes under somebody else's. A line
  that looks like a secret stops it.
- The assistant has three tools: search, install (asked, and the skill still waits for review) and
  publish (asked every time, never remembered).

## Consequences
- A new account can do useful things at once, and each shipped skill has to be kept right when a tool
  changes: the test on tool names fails first.
- Text written by strangers reaches the assistant only after the person approved it. The review is the
  protection, as for imported files: the screen shows every step and every file.
- The catalog must accept `kind=skill`; with one that does not yet, the list is empty and publishing
  says why.

## Rejected
- **A suggestion to install skills at the first start**: one more question at the moment people have
  the least idea of the answer.
- **Shipped skills read from the binary, without a copy**: nobody could change one, which is half of
  the point of a skill.
- **Overwriting changed skills, with a backup**: nobody reads backups.
- **A second catalog for skills**: two keys, two review queues and two policies for the same promise.
