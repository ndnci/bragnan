# Your profile and your spaces

## Your name

**My Bragnan → Profile** has your first name and your last name. Bragnan calls you by the first; the others see both. The last
name can stay empty. If you had an account before the two were apart, the first word of your name became your first name and
the rest your last name: correct it there if it is not right.

In the terminal: `bragnan settings set first-name Ada`, and `last-name`. Or ask Bragnan to change it.

## Your time zone

Reminders, automations, quiet hours and what Bragnan calls "today" go by the time zone of **My Bragnan → Profile**.

- **A new account takes the one of your device.** An account made by the installer or by a company directory did not know it: the first time you open Bragnan, it takes the time zone of the device you are on.
- **When the two do not agree**, for example after a move, the home screen asks you once which one to follow. If you keep yours, it does not ask about that place again, on any device. It says nothing when both
  show the same time all year, such as Paris and Brussels.
- **Use this device's time zone**, under the list, takes it in one press.
- **What is already planned** keeps the time zone it was made with. When you change yours, Bragnan asks whether to move it: each automation and reminder then keeps its hour on the clock, 08:00 stays 08:00.

The phone app does the same, with the button in its **Settings**. In the terminal, `bragnan settings set timezone here` takes the one of the computer, and `--schedules-from UTC` also moves what goes by UTC. Or ask Bragnan to change it.

## Your picture

Everyone on an instance is shown by a small round picture: in the menu of the avatar, in the
lists of members of a space, next to the people a secret is shared with. Choose yours in
**My Bragnan → Profile → Change picture**:

- **Upload a photo**: a PNG, JPEG or WebP file of 10 MB at most. Bragnan crops it to a centred
  square, turns it upright, scales it down and saves a new copy: what the file carried besides
  the picture (the place a photo was taken, for example) is not kept. SVG files are refused.
- **A drawn avatar**, if you prefer not to show a photo: ten of them, five feminine and five
  masculine, with different skin tones and hair colours.
- **Your initials**, the first letters of your name, until you choose something else.

Only you change your picture. Your photo is seen by you and by the people you share a space with;
someone who shares no space with you never receives it.

## Your spaces

A space holds files and secrets. Everyone has a personal space that only they see, and
can create shared spaces for a family or a team (**My Bragnan → People**). The same page lists your
personal space first, then the shared ones with their members and roles.

### A name and an icon

The owners and administrators of a space choose its name and its icon with **Edit**; other members
see the button turned off, with the reason. An icon is either:

- the first letter of the name, or one of 24 symbols (a house, a briefcase, a rocket…), in one of
  ten colours that read well in the light and the dark theme;
- or a picture, uploaded like a photo above. Its members see it, nobody else.

Your personal space is called **Personal** in your language until you rename it; from then on it
shows the name you gave it. Renaming it back to "Personal" brings the translated name back.

### Inviting into a space

In **My Bragnan → People**, each shared space that you run has an **Invite** button. In the phone app, it is in **Shared spaces**, **Members**.

- **Someone here**: look for somebody who has an account on this instance, by name. They are told in Bragnan, and by the other
  ways they chose, and join once they accept. Whom you find [is decided by your instance](team.md#who-can-be-invited-by-name); their email address is never shown.
- **By email**: Bragnan sends a link, or you give it yourself. It is the way for somebody who has no account yet.

The invitations that wait for your own answer are at the top of the same screen. Once you accept or decline one, its notification is read by itself.

**Settings**, beside it, holds what is set for everybody in the space: who may choose the model there, and the
[instructions](topic-instructions.md) Bragnan follows. Every member reads them; its owners and administrators change them.

In the terminal: `bragnan spaces members <space>`, `bragnan spaces invite <space> <name or email>`, and `bragnan spaces invitations` for those you received.

### Ask Bragnan to do it

"Make a space for the book club, invite sam@example.org and kim@example.org, and put a table of the books in it." Bragnan makes the space, asks you before it invites
anybody, then makes the table there. You can also ask who is in a space, who has not answered, or to change a role, remove somebody or cancel an invitation.

- **Somebody who has an account here** can be invited by their name: "invite Kim to the book club". It finds only those you can find yourself.
- **It asks you each time**, with each name and each role, even in a conversation where you [accept everything](accept-everything.md).
- **It can do what you can do**: it invites only to the spaces that you run. It makes nobody an owner, and deletes no space.
- **The email with the link leaves from your instance.** If it cannot send email, Bragnan says so: the link is beside the invitation in **My Bragnan → People**, for you to give.
- An automation never invites anybody.

### Switching spaces

When you are in more than one space, the menu of the avatar shows the icon of the one that is open, at the end of the line of
your name. Press it for the list: the first five are there at once, and the others are found by their name. The one
you choose is the one **Files** opens, and new secrets go there when you can write in it. The
choice is kept on the device, so a phone and a computer can each have their own.

At the end of the same list, **Show “…” in the bar at the top** keeps the open space one press away, and **Shared spaces** opens
their conversations and their settings.

## Conversations of a shared space

The members of a shared space can write to Bragnan together. Everybody in the space reads the messages and the answers, and
anybody who may write in it can go on with them.

- **From the home screen**: open the shared space from the menu of the avatar. A label over the message box then says who reads
  what you write. It says **Only me** until you choose **Everybody in…**.
- **From Shared spaces**, in the list of the spaces of that menu: the conversations of the space, the last one first, with a dot on those that
  hold something new. The same screen has the settings of the space: its name and icon, its instructions, its models, its members and
  the invitations that wait, the pages shown to it, and the groups of your chat apps that are about it.

**Bragnan uses what the space shares, and nothing of yours.** In such a conversation it reads and changes the files, the tasks and the
tables of the space, and reads the web. It has no memory, email, calendar nor file of anybody, because everybody reads what it answers. For
something of your own, ask it with **Only me**. Files you attach go into the space.

**Each request is its author's.** It counts in their spending limits, uses their model, and only they stop it or answer what it asks. The
others see that Bragnan is working, then the answer. They never see the steps, the model nor the cost.

- **Tell me** sends you a notification each time somebody else is answered in the conversation.
- Whoever writes in the space can name a conversation. Whoever began it, and the owners and administrators of the space, can delete it, for everybody.
- Somebody who may only read the space reads its conversations without writing in them. Somebody who leaves the space no longer sees them;
  what they wrote stays for the others, until their account is deleted.

### Automations of a shared space

An automation can answer everybody in a space: the menu of the week for the family, what is late for a team. In **Shared spaces → Automations**, choose
**New automation for this space**; or open one of yours in **Automations** and choose the space under **Who reads the answer?**.

- Its answers go to one conversation of the space, where everybody can go on with them. It uses what the space shares and nothing of yours.
- **Every member is told**, on the channels they chose for their notifications. Whoever does not want it presses **Tells me** beside the
  automation, or in its conversation: it is for them alone, and the others are still told. You can do it before it ever answered.
- **Your morning brief can tell you what it answered**, instead of a notification: press **In my brief** beside it, or choose your spaces in
  **My Bragnan → Morning brief**. ([Told in the morning brief](../operations/automations.md#told-in-the-morning-brief))
- You alone change it, and its cost is yours. The owners and the administrators of the space can pause it: you are told, and you can turn it on again.

In the terminal: `bragnan spaces`, `bragnan spaces show <conversation>`, `bragnan spaces ask <space> "What is left to do?"`, `bragnan spaces automations <space>`. An
administrator can turn these conversations off in **Administration → Features**.

## Shortcuts at the top

Each row of the menu of the avatar has an eye at its end, which shows when you point at it (always on a touch
screen). It puts that row in the bar at the top, between the search and the notifications: a screen, a space, the
theme or signing out. For a space, it is at the end of the list of the spaces. The same eye, closed, takes it away. They are yours, on every device, and none is there at
first. In the terminal: `bragnan settings set shortcuts files,tasks,theme`, or `none`; or ask Bragnan.

## For developers

The API is in the `profile` and `workspaces` groups of the [endpoints](/reference/api-endpoints):
`PUT /api/v1/me/avatar` (a drawn avatar or the initials), `PUT /api/v1/me/picture` (the raw file
as the body), `PATCH /api/v1/workspaces/{id}` (the name), `PUT /api/v1/workspaces/{id}/icon` and
`PUT /api/v1/workspaces/{id}/picture`. `GET /api/v1/me` returns the `avatar` of the person and the
`icon` and `default_name` of each space. Pictures are read from the `picture_url` given there; the
address changes when the picture does. The decisions behind this are in ADR-0067.
