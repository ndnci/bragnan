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

### Ask Bragnan to do it

"Make a space for the book club, invite sam@example.org and kim@example.org, and put a table of the books in it." Bragnan makes the space, asks you before it invites
anybody, then makes the table there. You can also ask who is in a space, who has not answered, or to change a role, remove somebody or cancel an invitation.

- **It asks you each time**, with each name and each role, even in a conversation where you [accept everything](accept-everything.md).
- **It can do what you can do**: it invites only to the spaces that you run. It makes nobody an owner, and deletes no space.
- **The email with the link leaves from your instance.** If it cannot send email, Bragnan says so: the link is beside the invitation in **My Bragnan → People**, for you to give.
- An automation never invites anybody.

### Switching spaces

When you are in more than one space, the menu of the avatar lists them under **Spaces**. The one
you choose is the one **Files** opens, and new secrets go there when you can write in it. The
choice is kept on the device, so a phone and a computer can each have their own.

## Shortcuts at the top

Each row of the menu of the avatar has an eye at its end, which shows when you point at it (always on a touch
screen). It puts that row in the bar at the top, between the search and the notifications: a screen, a space, the
theme or signing out. The same eye, closed, takes it away. They are yours, on every device, and none is there at
first. In the terminal: `bragnan settings set shortcuts files,tasks,theme`, or `none`; or ask Bragnan.

## For developers

The API is in the `profile` and `workspaces` groups of the [endpoints](/reference/api-endpoints):
`PUT /api/v1/me/avatar` (a drawn avatar or the initials), `PUT /api/v1/me/picture` (the raw file
as the body), `PATCH /api/v1/workspaces/{id}` (the name), `PUT /api/v1/workspaces/{id}/icon` and
`PUT /api/v1/workspaces/{id}/picture`. `GET /api/v1/me` returns the `avatar` of the person and the
`icon` and `default_name` of each space. Pictures are read from the `picture_url` given there; the
address changes when the picture does. The decisions behind this are in ADR-0067.
