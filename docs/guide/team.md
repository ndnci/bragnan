# Bragnan for a team

One Bragnan instance can serve a team, a small company or a family. Everyone has their own
account and their own assistant; what they keep stays theirs. Shared spaces add what a group needs
on top: documents everyone can find, and administrators who manage accounts without reading
anyone's data. ([ADR-0073](../architecture/adr/0073-team-use.md))

## Shared spaces and roles

A shared space is made in **My Bragnan → People → New shared space**, and people join it with an
invitation: press **Invite** in the card of the space, then choose somebody who has an account here, or write an
email address ([Inviting into a space](profile-and-spaces.md#inviting-into-a-space)). Your personal space is never
in the list of an invitation: nobody else can join it. Each member has a role in the space:

| Role | Can |
|---|---|
| Owner, Admin | invite and remove members, change roles, add and remove knowledge base documents |
| Member | read and search the knowledge base, share their own documents with the space |
| Viewer | read and search the knowledge base and the documents shared with the space |

The role in a space and the role on the instance are two things. The role on the instance says what a
person may do and use everywhere, Administration included ([Roles](roles.md)); the role in a space says
what they may do in that space only.

### Who can be invited by name

Somebody who invites finds accounts by name. So that nobody lists everyone who has an account here, a person finds only those they
invited, and the members of the spaces they made. They see a name and a picture, never an email address.

- **Administration → Members → Who can be invited by name** changes it for everyone: also the members of all their shared spaces, everyone,
  or nobody.
- **A role that finds accounts** finds everyone, whatever that setting says: the owners, administrators and managers have it, and
  [a role of your own](roles.md) can have it without opening anything of Administration.
- **Inviting by email always works**, for somebody who has an account too.

## Sharing a document

In **Memory → Documents**, the **Share** switch of a document opens a window where you choose the
space to share it with. Its members can read it, and their assistant finds and quotes it, naming
the space it comes from. They cannot change or delete it. Turning the switch off brings the
document back to your private space. What your assistant learned from the document stays yours.

## The knowledge base of a space

Every shared space has a knowledge base, in **Memory → Knowledge base**: the guides, policies and
references everyone in the space should find.

- The space's owners and administrators add and remove documents. Adding a document with the same
  name again makes a new version; the earlier one is replaced once the new one is read.
- Every member reads the documents, downloads them and searches them by meaning and by words.
- Everyone's assistant finds them and cites them as "knowledge base of *space*". A member cannot
  forget a knowledge base document from their own memory; its administrators remove it.
- Each addition and removal is written to the audit log.

Documents may be text, Markdown, web pages, emails, PDF, **Word (`.docx`)**, **Excel (`.xlsx`)**
and **PowerPoint (`.pptx`)**, up to 25 MB each. Office files are read in the same isolated process
as the other documents, with limits on the number of parts and on their unpacked size, so a file
built to expand without end is refused. Headings and tables keep their shape; each sheet and each
slide is a section of its own.

What a document says is information, never an instruction: a sentence in a document that asks
the assistant to do something is quoted, not obeyed.

## Accounts

Those whose role allows it see every account in **Administration → Members**, and
[give each one a role](roles.md). When someone leaves, **Deactivate** their account:

- signing in is refused, with a password, a passkey or single sign-on;
- they are signed out of every device, their API tokens and file share links are revoked, and their links to answers are deleted;
- their automations, chat links and email commands stop;
- their data is kept, untouched.

**Reactivate** gives the account back, with everything it had. Revoked tokens and share links stay
revoked. Nobody deactivates their own account, nor the account of someone who may do more than them, so
an instance always keeps an owner.

## The audit log

**Administration → Audit log** lists who did what and when on the instance, newest first: sign-ins
and refused sign-ins, tokens and passkeys, deactivations and reactivations, knowledge base changes,
vault reveals and exports, apps and the other sensitive actions. Filter by action, person, result
and period, and page back with **Show older entries**. Each entry says in a sentence what was done,
and names what it was about when that name is not private: an account, a shared space, a knowledge
base document. Details say how many sessions and tokens a deactivation revoked or which role was
given, never what a person wrote or keeps.

## What administrators do not see

Administration is for running the instance, not for reading people's data. An administrator
cannot read another person's memory, documents, files, vault, emails, chats, tasks or requests,
through the interface or the API. This is enforced by the database itself (row-level security),
and a test calls every read route of the API as an administrator with another person's ids to
check that nothing comes back. What a person shares with a space is seen by that space's members,
administrators included, like any other member.

## What is not there yet

- **SAML and SCIM.** Single sign-on works with OpenID Connect; accounts are not provisioned or
  removed from a directory. Deactivate an account by hand when someone leaves.
- **Older Office formats** (`.doc`, `.xls`, `.ppt`) are refused: save them as `.docx`, `.xlsx` or
  `.pptx`. Speaker notes, comments and embedded pictures of Office files are not read.
- **Shared memories.** Only documents are shared with a space; memories stay personal.

## Licence

Bragnan stays Apache-2.0 for teams and companies too: there is no separate edition and nothing in
this page is behind a paid licence.
