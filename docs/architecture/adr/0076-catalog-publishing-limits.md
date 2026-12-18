# ADR-0076: Limits on publishing apps to the catalog

Status: Accepted · Date: 2026-12-18

## Context
Instances send apps written by their people to the public catalog (ADR-0065), where people review
each one before anyone can install it. Until now any signed-in person could publish, the instance
counted nothing, and the catalog limited requests per IP address only: it registers an instance key
on first sight (trust on first use), so one machine could make as many keys as it liked, each with
a fresh allowance. Every publication costs the reviewers time, and an instance open to sign-ups,
or a script making keys, could flood the queue.

App stores face the same problem and answer it the same way: who may submit is a decision of the
account owner, each developer has a small number of submissions a day and a short queue waiting
for review, newcomers get less than publishers with a history, and repeated refusals slow an
account down before anything else.

## Decision
Two doors, each with its own limits; neither trusts the other.

- **On the instance** (this repository), checked in `bragnan_apps::market::publish`, the one path
  for the API and the assistant's tool, under a lock held until the publication is stored:
  - who may publish is an administrator's choice in Administration → Apps
    (`instance_settings.apps_publishers`): `admins` (the default), `everyone` or `nobody`;
  - each person: 3 publications in 24 hours and 3 waiting for review at most;
  - the instance: 10 in 24 hours and 10 waiting. Counting across people goes through
    `app_publish_counts()` (`SECURITY DEFINER`, counts and times only), since a person's own rows
    are all row-level security shows them;
  - a refusal is `429` with a field code on `app` (`person_daily_limit`, `person_pending_limit`,
    `instance_daily_limit`, `instance_pending_limit`) and a message saying when the next one is
    possible; the policy refusals are `422` (`publishing_off`, `publishing_admins_only`).
  - Submissions to a registry an instance serves itself (ADR-0020) get a per-person limit too: 3
    waiting for review, and 10 a day that reached the reviewers (what the automatic checks refuse
    costs them nothing, and fixing it is how a package gets right). Administrators, its reviewers,
    are not counted.
- **On the catalog** (bragnan-cloud), counted per instance key **after** the signature is checked
  (a limit on the raw header would let anyone spend another instance's allowance by sending its
  public key), before the package is read:
  - a key with an accepted publication: 10 in 24 hours, 5 waiting; a key without one: 3 and 2;
  - at most 3 new keys registered from one address a day;
  - 5 refusals in 30 days: the key may publish once a day, and its submissions carry a check that
    tells the reviewers why;
  - more than 500 publications waiting in all: keys without an accepted publication are told the
    queue is full; publishers with a history still go through.
  - Answers are `429` with the codes of the registry contract (`registry-api.md`); the instance
    shows the catalog's message as it does for every refusal.

## Consequences
- A member of an instance cannot publish until an administrator opens publishing; instances that
  relied on members publishing have to say so once.
- The numbers are constants in `crates/apps/src/limits.rs` and in the catalog's quotas; changing
  them is a code change with its tests, not a setting, so every instance and the catalog agree.
- The catalog still blocks an instance by hand (operator area); the limits only slow down what
  nobody has looked at yet.
