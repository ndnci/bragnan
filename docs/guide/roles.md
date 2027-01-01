# Roles: what each person may do

Every account on your instance has a role. It says what the person may do and use, and how much they may
spend. You find yours in **My Bragnan → Profile → Your role here**.

## The roles that come with Bragnan

| Role | For |
|---|---|
| **Owner** | Everything, and the only role that can make owners. Whoever sets Bragnan up is the first. |
| **Administrator** | Runs the instance: people, models, limits, connections, the server. Cannot change an owner. |
| **Manager** | Looks after people and spending, and reads the audit log. Does not touch the server or the models. |
| **Member** | Uses everything Bragnan can do for them. Nothing of Administration. |
| **Restricted member** | Asks Bragnan and keeps files, tasks and memories. No code, no browser, no connected accounts, no payments. |
| **Guest** | Only reads what is shared with them, and manages their own account. |

These roles never change, so what you read here stays true on every instance. To adjust one, duplicate it.

## Write your own

In **Administration → Roles**, press **Duplicate** on the closest role, or **New role**. Then choose:

- **what it allows**, one switch at a time. One group is about using Bragnan (asking, adding and changing
  things, automations, deep research, code, the internet for code, the workshop, the browser, images and sounds, connected
  accounts, their own models, publishing, API tokens, share links, cards, payments). The other runs the
  instance, one switch for each part of Administration: people, finding accounts by name when one invites, roles, the audit log, models, spending, what
  Bragnan may do, apps, connected services, the server;
- **how much Bragnan asks** for those who have it: as the instance, careful or free (see
  [Autonomy](autonomy.md));
- **its limits**: an amount over a day, a week or a month, an amount for one request, and how many
  requests may run at once. They add to the spending limits of the instance and of the person: the strictest one
  counts.

A change applies at once to everyone who has the role. A role someone has, or that an open invitation gives,
cannot be deleted.

## Give a role

- To someone who has an account: **Administration → Members → Change role**.
- To someone new: choose **Role on this instance** in the invitation. Otherwise they are a member.

You cannot give a role that allows more than yours, change your own, or change the account of someone who may
do more than you. An instance therefore always keeps an owner.

## What happens when a role does not allow something

- The sections of Administration it does not open are not in the menu. Elsewhere, what is there stays
  readable, and a line at the top says what the role does not include.
- The assistant is not given the tools the role leaves out, whatever it is asked or reads.
- Automations that need it are skipped and say why. Reminders go on. API tokens and share links stop working,
  and work again if the role comes back.
- Stopping, disconnecting and deleting a connection always stay possible.

The server and the database check all this, not only the screens.

## No owner can sign in any more

On the server, `bragnan admin give-role --email you@example.org --role owner` gives an account the owner role.
See the [command line](../operations/cli.md).

Roles in a shared space are something else: they say what a member does in that space only. See
[Bragnan for a team](team.md).

[How it was decided](../architecture/adr/0096-roles.md)
