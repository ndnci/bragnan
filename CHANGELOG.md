# Changelog

All notable changes are listed here, newest first. Versions follow
[Semantic Versioning](https://semver.org); the release workflow adds each version's notes from
its Conventional Commits.

## Unreleased

Nothing yet.

## 0.38.0 — 2027-01-02

### Home
- **Your home, in Bragnan**: a new **Home** shows your lights, shutters, heating, locks, music and sensors room by room, as they are now, and commands them, on the web, on your phone and in a terminal. Connect your Home Assistant with its address and a key: every device comes by itself, with its name and its room. Turn it on in **My Bragnan → Features**.
  ([Its page](https://github.com/ndnci/bragnan/blob/main/docs/guide/home.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/05237b4e-86b8-4065-8b67-b22acad161ed"><img src="https://github.com/user-attachments/assets/bf7c8148-2f74-451a-9ae3-6fff60312dc5" alt="The screen Home: a bedroom, a garage, a garden, a kitchen and a living room, each with its lights, shutters, heating and sensors" width="720"></picture>

- **As many homes as you have**, each with one or several systems. Give a device another name or another room, or hide it, without changing anything in its own system.
- **openHAB, Jeedom, Homey Pro and Hubitat** connect to a home, beside Home Assistant. Their devices come by themselves with their rooms, and one home can gather several systems.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/8039bd41-87ed-4f74-8bd7-180cbcf5e83d"><img src="https://github.com/user-attachments/assets/664477a6-026a-47e4-b2e0-2ff222764771" alt="The five systems a home can connect" width="720"></picture>

- **Let people in**: somebody you share a space with, or everyone in it, sees your home, commands it or manages it. They receive a notification, and nobody ever sees your key.
- **Ask Bragnan about your home, or to change something there**: “Is the garage closed?”, “How warm is it upstairs?”, “Turn off the living room”. It knows the names and the rooms you gave, and works in every home that is open to you. It asks you before it changes anything, with the name of each device, unless you allow it in **My Bragnan → Permissions**.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/beffe419-9e05-402a-b8fd-83c375e2d60d"><img src="https://github.com/user-attachments/assets/28d3d66b-446b-461f-b374-957021e1fdd5" alt="Turning off the lights of a room: each device is named before anything changes" width="720"></picture>

- **A door is never opened without you**: unlocking, and opening a garage, a door or a gate, asks you every time, whatever you allowed before, even in a conversation where you accept everything.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/3bb7b3ff-86d6-4793-9773-647fee7792bc"><img src="https://github.com/user-attachments/assets/b44fc3fd-096d-431e-b150-af510aa27bb9" alt="Unlocking a door asks every time" width="720"></picture>

- **Connected home**, a new widget: the lights, the shutters, the locks, the heating and the scenes of a home that is open to you, on your page, on the web and on your phone. Nothing happens without a press, and unlocking or opening a door asks you first. On a page you share, only whoever may open that home sees them.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/7963ee22-6001-4f32-8b80-41697d604e54"><img src="https://github.com/user-attachments/assets/368fe932-1870-4184-b705-da50f8b325b4" alt="The widget of a connected home: a lamp, the heating, the front door, a shutter, the garage, a radio, the garden and a scene" width="720"></picture>

### Pages
- **Habits**: write what you want to do each day, or some days of a week, and tick the days you did it. You see your days in a row. On a page you share, everyone has their own days, and nobody sees yours.
- **Whose turn**: the bins, the plants, the notes of the meeting. Choose who takes turns and how often; the widget says whose turn it is and who comes after. Somebody can skip, swap with another person, or say that it is done.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/1c47560e-4211-4845-9489-9d630188957c"><img src="https://github.com/user-attachments/assets/081f57e1-f249-4699-aa05-7b68f6831a03" alt="Habits with the days that were ticked, and whose turn it is to water the plants" width="720"></picture>

- **On this day**: your pictures taken on this day in earlier years. The day is the one the camera wrote, read on your server.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/0bb7fd2e-5157-45e5-96a9-48015aed1a24"><img src="https://github.com/user-attachments/assets/895d6ecf-678e-4503-81fd-ab6522e41cdb" alt="Pictures taken on this day, one year and five years ago" width="420"></picture>

- **Text kept up to date**: say what to write, how often and the most it may cost in a month, and Bragnan writes it again by itself on your page: what is on in town, where a project stands. It says what the month cost so far, stops when you no longer look at it, and goes on when you come back. It can also show what one of your automations last answered.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/3f417ef7-eefe-47ad-b0de-bb1e253bc367"><img src="https://github.com/user-attachments/assets/1eb48540-6339-4b88-b385-a9c955cdbbe9" alt="The widget of a text kept up to date: what is on in town this week, when it was written, when the next one comes and what the month cost" width="720"></picture>

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/183dda09-d21a-4ef8-93df-91417bd57590"><img src="https://github.com/user-attachments/assets/312bac4f-ad72-456f-9b49-59d49f79f51a" alt="The form of a text kept up to date: what to write, how often, on which days and the most it may cost in a month" width="438"></picture>

- **News**: choose the sites you follow, and read their last articles in one list. The address of a site is enough. Your server reads them, so these sites do not know who looks at your page.
- **Morning brief**: what Bragnan told you this morning stays in sight, with the time of the one to come.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/a2d1b405-e5e7-48ac-b594-74b6d6b9dc43"><img src="https://github.com/user-attachments/assets/7da94b02-93b6-4bc5-bc4b-5dd2df61ec2d" alt="A page with the morning brief, the conversations of a space and the news of two sites" width="720"></picture>

- **Conversation of a space**: what your family or your team says to Bragnan, on your page. Open a conversation, answer or begin another without leaving it.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/fe957244-a86d-4bc1-a46e-f6cb767010af"><img src="https://github.com/user-attachments/assets/fc64c24a-2c9c-4ecf-b5ec-34087ea45b56" alt="A conversation of a space opened on the page, with the box to answer" width="560"></picture>

- **Move cards on a page**: when the Table widget shows a view in columns, its rows are cards. Take one to another column, and the table, the charts and the totals follow.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/6a3a1d64-693c-40bd-8ead-f7a90cd003a2"><img src="https://github.com/user-attachments/assets/f845690a-1c48-4a73-a1af-ab00a9124456" alt="The cards of a table on a page, in a column for each state" width="720"></picture>

- **Form**, a new widget: choose a table and the columns to fill in, and add a row without leaving the page.
- **Gauge**: in the Data widget, a number can be drawn as a half ring that fills up until an amount, or until another number of the page. The page "A budget" begins with one, and with a form to add an expense.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/d07ff3ea-0773-4cbf-a554-bd250fb7f8b5"><img src="https://github.com/user-attachments/assets/b02f233b-ec2b-4ade-8e1f-f17a0efb5819" alt="A page for a budget: a gauge of what is spent, and a form that adds an expense" width="720"></picture>

- **QR code**, a new widget: an address or some words, to read with a phone.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/cd0762b8-96d3-4111-a513-92dce9019568"><img src="https://github.com/user-attachments/assets/5a496ab2-39df-40f0-a96a-2f8c50132adc" alt="A QR code on a page" width="360"></picture>

- **Who takes part in "Whose turn"**: people are badges with their picture. Besides names written by hand, type `@` to choose people who have an account, or take everyone who can open the page or everyone in a shared space. Whoever joins or leaves later is followed by itself, and the turn stays with the same person. Somebody whose account is closed takes no turn.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/fa6131ac-205c-4e49-bd6f-bdf00cd96966"><img src="https://github.com/user-attachments/assets/8ba7130b-9a7e-4db6-9772-bc3a08b4402d" alt="An @ opens the list of those who have an account, with their picture: who can open the page, then a shared space" width="440"></picture>

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/9e1b8f22-8a99-4734-95c7-efe3dad12050"><img src="https://github.com/user-attachments/assets/c9a93c1f-5474-47b5-a50b-5b0fc8a24937" alt="People are badges with their picture, next to everyone in a shared space" width="440"></picture>

- **Told of your turn**: Bragnan tells you when it is yours, in the morning or as soon as somebody gives it to you. Turn that off and on again with the bell of the widget, or for all of them in your notifications.

### Bragnan
- **A feature you hid comes back in one click**: when you look for something you took out of your menus, Bragnan says so and shows a card with a button that puts it back. What is off for everyone already had its own: an administrator turns it on, and the others ask for it.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/1b711440-bd3e-4ab7-b385-acf23d683f00"><img src="https://github.com/user-attachments/assets/cf9b82ab-06c0-40b0-b970-c90b65b4b29f" alt="You took Tables out of your menus: the card puts it back in one click" width="660"></picture>

## 0.37.0 — 2027-01-02

### Your pages
- **Eight pages are ready to use**: a trip, a budget, an event, a project, the home, an open-source project, and fuller ones for your day and your work. They come with examples you replace: change the destination of the trip and the weather, the map and the
  sums follow; add an expense to the budget and its charts change.
  ([What is on each](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md#make-a-page))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/ba024ee8-8c44-4487-953e-0726c10072fb"><img src="https://github.com/user-attachments/assets/73b56c3a-0ac3-4560-ab22-bba5ec77413c" alt="A trip, as it is made: the weather, the map and the days left follow the form" width="720"></picture>

- **A new page is made one step at a time**: what it begins with, its name and its look, then a picture if you want one. **Ask Bragnan** is the first choice.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/1f855c52-71e3-4999-a2a1-8e392e7dd340"><img src="https://github.com/user-attachments/assets/a3abbea8-9ecf-4553-9164-3a17d04647ea" alt="The first step of a new page: ask Bragnan, or begin with a page that is ready" width="720"></picture>

- **Press the photo you chose again to take it off**, behind a page.
- A widget that waits for data says which one, such as the city of the weather.
- In the phone app, the photos to put behind a page no longer cover each other.

### Files
- **Choose a file by going through your folders**, wherever one is asked for: the picture of a page, a widget, a cell of a table, the files of a guidance, a sorting rule, "Move to"… It is the explorer of Files, in a window. A file you send from there, or a folder you make, is chosen at once.
  ([Its page](https://github.com/ndnci/bragnan/blob/main/docs/guide/files.md#choosing-a-file-elsewhere))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/9d338ccd-c620-47a1-9b06-74c3008ba5d2"><img src="https://github.com/user-attachments/assets/071a2a23-d3e4-45df-ae14-688e599fc88e" alt="The window that chooses a file: the folders of Bragnan, with a file selected" width="720"></picture>

- **Import a file that is in Bragnan already**: tables, contacts, bank statements, documents, skills, packs and the archive of another assistant ask whether the file is on your computer or in your files. It is only read.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/7565400d-a6dd-4e30-a115-7ffb77073dc3"><img src="https://github.com/user-attachments/assets/6c1ec981-28b9-4071-b0ed-37e5c03bfdfd" alt="Importing a table: from this computer, or from the files of Bragnan" width="720"></picture>

- The phone app has the same window, at the same places.

### Shared spaces
- **Invite somebody by their name** when they have an account on your instance: press **Invite** in the card of a shared space, and look for them. They are told in Bragnan and join once they accept. You never see their email address.
  ([Inviting into a space](https://github.com/ndnci/bragnan/blob/main/docs/guide/profile-and-spaces.md#inviting-into-a-space))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/66a627ed-7d8d-4bba-99a6-1c331385779d"><img src="https://github.com/user-attachments/assets/b78dda2b-c002-4344-bedb-e399cdf36c95" alt="Inviting somebody who has an account, by their name" width="720"></picture>

- **You find only people you know**: those you invited, and the members of the spaces you made. Administrators and managers find everyone, and **Administration, Members** has a setting that changes it for the others.
- **Settings of a space** has its own button: the models that may be chosen there and its instructions are no longer above its members.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/576e66cd-adbb-42cf-9c12-cb870807a14e"><img src="https://github.com/user-attachments/assets/5afdbaed-1c4b-4b99-84a0-a650f85f60c7" alt="A shared space, with its settings behind a button of their own" width="720"></picture>

- **Invite someone**, in Invitations, no longer puts the person in a shared space unless you choose one.
- In the phone app, a shared space shows its members and its settings. You invite people there, and answer the invitations you receive.
- In the terminal: `bragnan spaces members`, `invite` and `invitations`.

## 0.36.0 — 2027-01-01

### Widgets of your pages
- **See a widget before you add it**: rest the pointer on one in **Add a widget**, and it shows as it will be, with made-up content. **Full screen** opens the same example large. On a phone, press the eye.
  The widgets are also in sections now: what you have, data, files and media, time and places…
  ([Its page](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md#put-something-on-it))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/7ccbb533-7704-478f-a029-88ba52458421"><img src="https://github.com/user-attachments/assets/39c0b980-d4e3-4161-97ed-fc2456def66b" alt="The window that adds a widget, with the preview of a chart under the pointer" width="720"></picture>

- **A symbol before the time**: a clock, a countdown and a timer can have one, their own or another you choose, such as a plane for a trip.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/cc9c5612-0c9b-4964-89cf-f3b9906ef934"><img src="https://github.com/user-attachments/assets/4ae929db-7ade-47da-adb0-17a361932169" alt="A countdown with a plane before the number of days" width="720"></picture>

- **A 3D object on a page**: a new widget shows a `.glb` or `.stl` model of your files, or a scene that Bragnan made, to turn around. No science kit is needed for 3D, and the screen of the kits now says so.

### Your pages
- **A page opens in its own shape**: while it is read, each widget is already at its place and at its size, with the outline
  of what it will show (lines for a list, bars for a chart, large figures for a clock), on the web and on the phone. Nothing
  jumps when the content comes.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/a435011d-23be-46b1-b338-93ebfb175e6a"><img src="https://github.com/user-attachments/assets/9866f35f-b14d-4ed1-be8f-c16a542b4464" alt="A page while it is read: each widget is already at its place" width="720"></picture>

- **A right click works on a page**: on a widget, it offers to change it, to arrange the page or to remove it; beside the
  widgets, it offers what the buttons of the page do.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/3439d81a-0837-4a2c-bda8-dffc5adffd50"><img src="https://github.com/user-attachments/assets/ecccc7c7-bdbd-4255-b8cd-78daf50a8e5f" alt="The menu of a right click on a widget" width="720"></picture>

- **A list that searches says so**: the city of the weather, a file or a folder show "Searching…" while your server looks,
  and "nothing matches" only once it has answered.

### Menus and pages
- **The same menu everywhere**: the settings of a page, your memory, a shared space, an app and a skill now have the menu of **My Bragnan**. On a phone it is a list, and what you press takes the whole screen, in place of a line of tabs that slid
  out of sight. The button back of the phone goes back to the list.

  | Before | After |
  | --- | --- |
  | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/1732c7b4-acf0-4ee6-93e2-e4cf1d7b18b0"><img src="https://github.com/user-attachments/assets/e4530457-7db3-4b9f-8f2e-e2164e5a744f" alt="The settings of a page on a phone: every page of them in a list" width="340"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/5bbe6724-cfca-465a-bad8-8e865a6b2470"><img src="https://github.com/user-attachments/assets/c5b5d9fe-2dd8-4ce9-915b-232303bb447c" alt="The settings of a page on a phone: every page of them in a list" width="340"></picture> |

- **Only what is for today**: the **Tasks** and **Calendar** widgets can keep to today, to tomorrow or to the next seven days, and a page can hold several of them. Today also shows the tasks that are late.
  ([Its page](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md#put-something-on-it))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/61f02865-1270-43f4-a62a-7f213fa3a772"><img src="https://github.com/user-attachments/assets/966ab1f6-b6f2-4ed9-87ad-ed2b45670b71" alt="The tasks of tomorrow, those of the next seven days, and the calendar of tomorrow, side by side on a page" width="720"></picture>

- **Ask Bragnan from a page**: a button at its top prepares the request for you, with the name of the page. Say what should change, read it, and send it.
- In the terminal, `bragnan pages put` takes `--with when=today` for tasks and the calendar, and `--with symbol=plane` for a clock, a countdown or a timer.

- **The lines of a menu no longer touch**: two lines that are both highlighted, as your space and the one the pointer is on,
  stay apart.

### Currencies on your pages
- **A new widget converts an amount** into the currencies you choose, with the rates the European Central Bank publishes each working day. Type the amount in the widget, or let it follow the data of the page,
  such as the budget of a garden party.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/ec25bec6-be32-430b-bdb1-6123024ecb9f"><img src="https://github.com/user-attachments/assets/59a7b313-7fef-410c-8e17-91eaec69fff3" alt="An amount in three currencies, on a page" width="520"></picture>

- **What you type stays on your Bragnan**: your server reads the same public file for everybody. An administrator can turn it off in **Administration → Features**.

### The menu of your avatar
- **Your spaces take one icon**: the space that is open is at the end of the line of your name, and the menu no longer grows
  with each space you join. Press the icon for the list, which opens over the menu: five spaces are there at once, and the
  others are found as you type. The same list puts the open space in the bar at the top, and leads to **Shared spaces**.

  | Before | After |
  | --- | --- |
  | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/f0ec5e22-cc38-4cc6-a11f-6e91fed277cf"><img src="https://github.com/user-attachments/assets/ed19d027-0efd-4f1b-a2a1-55b60fac6277" alt="The menu of the avatar with eight spaces: one icon, and a list over it" width="340"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/df01ceff-0443-4d41-bf52-15b1c2aa9b66"><img src="https://github.com/user-attachments/assets/566d7bf4-91ad-4b59-b5b3-ff4d243a74ae" alt="The menu of the avatar with eight spaces: one icon, and a list over it" width="340"></picture> |

### The count of installations
- **If you agreed that your installation is counted, it now also says its version within the hour after an update**, not only once a week.
  The message is the same (a random number made for this only, and the version), and your installation stays one installation. When a
  version has a security hole, this tells how many still run it. Nothing leaves without your yes, which you can take back in
  **Administration → Updates**.

### Security
- **Fixed:** two flaws in the part that connects over SSH when you bring another assistant (russh, GHSA-m368-c43x-645j and GHSA-2g9f-8rqf-xc75). A server that
  means harm could fill the memory of Bragnan, and a server that changed its key in the middle of a connection was not refused.

## 0.35.0 — 2027-01-01

### Automations
- **An automation keeps your instructions**: say once how you want the work done, such as "always make the cover with my script", and Bragnan writes it in the automation, where it is read each time. You see it on its
  page, under **Your instructions**, and can change it there. Before, what you said in a conversation could be forgotten at the next run.
  ([Your instructions](https://docs.bragnan.com/operations/automations#your-instructions))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/d15e20b4-c522-4ebf-a7a3-ff0e346ec63d"><img src="https://github.com/user-attachments/assets/8e96cad3-e748-4a76-804f-a32d0974db90" alt="The page of an automation, with your instructions" width="720"></picture>

### Sites, your own code and more charts on your pages
- **Website**: the page of another site inside yours, such as a map, a form or a dashboard. Paste its address, or the code it gives under "Share" or "Embed". When a site refuses to be shown elsewhere, you are told before you add it.
- **HTML**: paste code, and see what it makes while you type. It sees nothing of your account, and loads nothing from other sites until you allow it.
  ([How they are kept apart](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md#a-site-or-your-own-code))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/78918280-dbfd-446b-93cc-f0464aec0e37"><img src="https://github.com/user-attachments/assets/6e1c4aed-6987-486c-aa01-eddcc211ae60" alt="The window of the HTML widget: the code, whether it may reach other sites, and what it makes" width="420"></picture>

- **Ten kinds of charts**: stacked bars, areas, donuts, radars, funnels, heat maps and clouds of points join bars, lines and pies, on your pages and in your tables. **Split by** gives a colour to each value of a second column.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/e319ec4d-703b-4aed-8d6a-2f70326bd6f4"><img src="https://github.com/user-attachments/assets/387ecb89-4305-4ad3-9dde-7834b763d306" alt="Two charts of a page: prices as bars, and the same quotes counted as a donut" width="720"></picture>

- **Videos and music are there at once**: the player shows on your page without a click, and plays when you press it. Its site receives the address of everyone who opens the page.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/af75c4be-3bae-4ff4-9ea3-50b315e2daf5"><img src="https://github.com/user-attachments/assets/77b23050-4523-4648-af5c-c3989d90e148" alt="A film ready to play on a page, and the moon drawn by a few lines of code" width="720"></picture>

### Your APIs on your pages
- **Data that comes from an API**: the temperature of a room, the level of a river, the tickets sold so far. In **Settings → Data** of a page, choose one of the APIs you connected, then an address it documents or one you type, press
  **Try it**, and pick the value you want in what it answered. No code, and nothing to describe.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/01778fd9-eda6-4eaf-a392-5cf13214b458"><img src="https://github.com/user-attachments/assets/a6295ddc-e283-4380-a49e-16608d042378" alt="A value chosen in what an API answered, for a page" width="720"></picture>

- **Every widget follows it**, like any other data: a note, a title, a formula, a slider of an answer.
- **Read only while you look**: your key is used while you have a page open that shows it, as often as you choose. The people you share the page with see what was read last, never the API.
- **It says how old it is**, and why when it could not be read. After three failures it stops, until you press **Read now**.

### Pages
- **Put a page back as it was**: when the assistant changed a page and you do not like it, one press at the top of the page takes back all that
  the request changed. You can also ask for it in words.
- **History of a page**, in its settings: every change with a small picture of the page just before it, and a way back that can be taken back too.
  The last 30 changes are kept, for 90 days.
  ([Go back to what a page was](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md#go-back-to-what-a-page-was))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4de8a970-dd27-40a0-b4ea-47a6e3abd8d5"><img src="https://github.com/user-attachments/assets/50e64165-c680-49f5-964a-5b67e5082c1a" alt="A page that Bragnan changed, with one press to put it back as it was" width="720"></picture>

### Memory and topics
- **A topic whose title misleads gets a better one at night**: Bragnan names a topic from your first request, and looks at it again once it knows more. It tells you the old title and the new one, and never changes one that you chose.
  ([Tidying the memory](https://github.com/ndnci/bragnan/blob/main/docs/guide/memory-tidying.md))

### Shared spaces
- **Ask Bragnan about your shared spaces and open one from the answer**: its name is a link to it, where the link used to lead to your account's list of people.

## 0.34.1 — 2027-01-01

### Requests
- **The time of a request is the time it worked**: one that you stopped in the evening and took up again in the morning counted the whole night, and said at once that it was taking too long.

### Automations
- **The requests of an automation have a topic named after it**: the name came from what its program had found that day, and the following ones could land elsewhere. Move one to another topic, and those after it go there too.

## 0.34.0 — 2027-01-01

### Automations
- **A program works in Bragnan by itself**: it reads and fills your tables, creates tasks, reads and writes files, looks at your calendar and calls the services you connected, without waking
  your assistant each time. It is faster, surer and costs nothing. You see on the card what it uses, on which table or service and how many times a day, before you approve it, and it can do nothing else.
  ([Programs](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#programs))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/92f6f2b2-6442-4a28-b34a-96eca4159eec"><img src="https://github.com/user-attachments/assets/996a2fc0-af71-43b1-b446-348465d68532" alt="The approval card of a program lists what it uses in Bragnan" width="720"></picture>

- **Testing a program changes nothing**: it reads for real, and shows what it would have written or sent.
- What each run did is one click away in the history: **See what it did in Bragnan**.
- **Code comes with its tests**: once the program of an automation works, Bragnan writes small checks for the days that are not like today, such as the next run or something missing, and corrects
  what they find. The card you approve says how many passed, and you can read them. Apps, scripts and projects get tests too. Writing takes longer, sometimes twice as long. It is on by default; you can turn it off in **My Bragnan → Assistant**, and an administrator in **Features**.
  ([Programs](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#programs))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/a4cab6a5-2513-4fe6-9e78-80ce711c5c9f"><img src="https://github.com/user-attachments/assets/3a54bc84-a777-42fa-b671-d55eddb54fca" alt="The card of a program: how many checks passed, and its tests to read" width="720"></picture>

### Together in a shared space
- **One message in the morning, however many spaces you are in**: your morning brief can tell what the automations of your shared spaces answered. Choose all your spaces,
  some or none, and keep any automation apart, such as the calendar of a club. The other members see no difference, and nothing is lost when the brief does not come.
  ([Told in the morning brief](https://docs.bragnan.com/operations/automations#told-in-the-morning-brief))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/142881e2-5ba2-4c92-8315-a4b1662e6bcb"><img src="https://github.com/user-attachments/assets/1dd52258-4f74-403d-b0b4-714950fa10e5" alt="The screen of the morning brief: which shared spaces it tells, and what comes after it" width="720"></picture>

- **Write to Bragnan with the others**: the members of a shared space have conversations that all of them read and go on with, with the files, the tasks and the
  tables of the space. ([Shared spaces](https://github.com/ndnci/bragnan/blob/main/docs/guide/profile-and-spaces.md#conversations-of-a-shared-space))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/e73c9eae-35be-4a76-b8f3-7965298f31fb"><img src="https://github.com/user-attachments/assets/2a5d53d4-1dde-4aec-b6d1-b53c7d050264" alt="A conversation of a shared space, where three people write to Bragnan" width="720"></picture>

- **You always see who reads what you write**: a label over the message box says "Only me" until you choose everybody in the space.
- **Nothing of yours is in it**: no memory, email, calendar nor file of anybody, whoever asks.
- **Shared spaces** has its place in the menu, with the conversations and the settings of each space. "Tell me" sends you a notification when somebody else is answered.
- **An automation can answer everybody in a space**: the menu of the week for the family, what is late for a team. Every member is told on the channels they chose, and can say no.

### New widgets for your pages
- **Map**: the places of a trip or your addresses on one map, with their days and notes, and the way between them. Search for a city, a museum or a street, or show the places of your data. A blue dot can show where you are:
  your position stays on your device.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/41279624-5fc5-48f1-8225-fd49b7cbc7e5"><img src="https://github.com/user-attachments/assets/4f2f9763-8d52-4b56-bcd8-6b193b16025b" alt="The page of a trip: a map of what to see, and a list everyone ticks" width="720"></picture>

- **Timeline**: what happens, day after day. Write the steps yourself, follow the dates of your data, show the rows of a table that has a date, or your calendar. What is behind folds away, today stands out.
- **Chart**: the rows of one of your tables, counted or added up by month, by person or by any choice, as bars, a line or a pie.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/0c480c87-a1ca-4452-a487-8adadf7e8957"><img src="https://github.com/user-attachments/assets/a88bca05-24d7-41e0-80af-6493fb36f352" alt="The page of a house: a table of quotes, and the same prices as a chart" width="720"></picture>

- **Video or music**: one of your files, or a page of YouTube, Spotify, SoundCloud, Vimeo or Dailymotion that plays on your page once you press.
- **Checklist**: what to do or to bring. Everyone who can change the page ticks the same list, and adds lines on the page itself.
- **Poll**: ask a question, and each person who sees the page votes.
- **Buttons**: one press adds a guest, opens another page, runs an automation or prepares a question for Bragnan.
- **Album**: the pictures of one of your folders.
- **Ask Bragnan for them**: "add a map with the stops of the trip" or "tick the passports" works too, and so does the terminal.

### The phone app
- **The data of a page open again on Android**: the settings of a page that has a list of places stopped the app.

## 0.33.0 — 2027-01-01

### Your assistant
- **Fast mode**: a switch in the **+** of the message box, for when a good answer in a few minutes is better than a complete one later. Bragnan makes a few
  searches together, opens only the pages that decide, never waits at a limit, and says what it did not check. You can turn it on while it works: it
  answers with what it has already found. After ten minutes of work, it offers it by itself, and goes on if you do nothing. An administrator can turn it off in Features.
  ([Fast mode](https://docs.bragnan.com/guide/fast-mode))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/a97ec7ce-82b3-4803-97a4-51dc65dd123f"><img src="https://github.com/user-attachments/assets/d896dc98-e123-440a-82cd-fa185fee7fcf" alt="After ten minutes of work, Bragnan offers to answer in fast mode with what it has found" width="720"></picture>

- **Launch a request again**: a button at the top of an answer, and in the menu of your message. One that failed or that you stopped goes on with what it had
  already found; one that was answered gets another answer, and the arrows under your message go from one to the other. Your message is never sent twice.
  In a chat app it is `/retry`, in a terminal `bragnan requests retry`.
  ([Asking again](https://docs.bragnan.com/guide/answers#launch-a-request-again))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/1a58d6ca-c98a-469d-bc1c-69f879ee6c31"><img src="https://github.com/user-attachments/assets/66b3696c-9d53-4a91-9858-c203b9b98946" alt="The button that launches a request again, at the top of its answer" width="720"></picture>

- **Accept everything**: a switch in the **+** of the message box. In this conversation, Bragnan stops asking before it acts, and what was waiting for you goes on
  at once. A label stays on screen as long as it is on, and its cross takes it back. It still asks before paying, before deleting an entry of the vault, before changing
  the settings of the instance, and when a page tries to steer it. An administrator can turn it off in Features.
  ([Accept everything](https://docs.bragnan.com/guide/accept-everything))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4f09fb54-0660-4aff-a39a-851122a8847a"><img src="https://github.com/user-attachments/assets/c4c6919a-de28-4d92-9214-ec0ddc3932aa" alt="The switch in the + of the message box: Accept everything, for this conversation" width="720"></picture>

- **What you chose is written above your question**: fast mode, deep research, goal, urgent, the check of the answer, and how much Bragnan thinks. When Bragnan
  chose a deep research by itself, the label says so and gives its reason.
- **A long action no longer loses a minute each time**: when one did not fit in a reply (a long program to write, for instance), Bragnan gives itself more room
  for the rest of the request.
- **Fixed:** in the phone app, a panel taller than its place could not be moved: its last choices were out of reach.

### Voice
- **Dictation for everyone, in one place**: an administrator chooses once what writes down what people say: their browser or phone, this server, or a shared
  provider. Nobody has to add a key or change a setting, and each person can still choose something else for themselves.
  ([Voice](https://docs.bragnan.com/operations/voice#for-everyone))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/64ce9418-04c8-4dc7-8c23-3888f6ba8122"><img src="https://github.com/user-attachments/assets/f74948cc-ce3b-49ab-b503-54ba57399991" alt="Dictation for everyone, chosen once in Administration, Voice" width="720"></picture>

- **The words appear while you speak**, with the speech of your server too, as long as it keeps up.
- **A better model for a small server**: Parakeet Ultra writes 25 languages of Europe with fewer mistakes than Whisper base, about twice as fast on two processors.
  Bragnan advises the model that suits your server and your language, and a window follows its download.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/323313ec-1853-4532-87b5-89739cf736c2"><img src="https://github.com/user-attachments/assets/79f82096-0148-4f11-a364-0d6386ec5eaa" alt="The download of a voice model, followed in its window" width="720"></picture>

- **What writes your words and what reads the answers are two choices**: use your server to dictate, and keep the voice of your phone to listen.

### Files
- **Files work as on a computer**: icons, a list or details, sorted as you like, with or without hidden files. Choose several with Ctrl, Shift or a frame drawn with the mouse, drag
  them onto a folder, cut, copy and paste, rename with F2, go back and forward. ([Files](https://github.com/ndnci/bragnan/blob/main/docs/guide/files.md))

  | Before | After |
  | --- | --- |
  | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/97071e2d-ab93-4bea-a80d-ac5d8aabaea8"><img src="https://github.com/user-attachments/assets/fa940e51-c505-4d99-98e1-3d38ff95b434" alt="The files, as on a computer: icons, places at the side, favorites" width="340"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/c2e56821-24a4-4318-9bc8-0923e8650dd0"><img src="https://github.com/user-attachments/assets/b83b028f-1b11-40ab-a586-a488e7cb4068" alt="The files, as on a computer: icons, places at the side, favorites" width="340"></picture> |

- **Your places at the side**: favorites, recent files, folders as a tree and drives. Folders can be favorites too.
- **When a name is already there, Bragnan asks**: keep both, replace or skip. What is replaced goes to the trash.
- What somebody else changes in a shared space, or what Bragnan adds, shows at once.
- **Your assistant tidies your files**: ask it to sort a folder, and it makes folders, renames, moves and copies, several at once. It asks before putting anything in another space.
- On your phone, move and copy files and folders, and find the recent ones. In the terminal, `bragnan files mv` and `bragnan files cp`.

### Right-click
- **A right-click opens a menu, everywhere on the web**: on a file, a task, an automation, a request, an item of the vault, what you can do with it; on an empty place, what the
  screen offers, such as a new folder, reload, or copy the link to this screen. With the menu key too, and with a long press on a touch screen.
  In a field, on selected text, on a picture and with Shift held, your browser's menu opens as before. My Bragnan, Profile, turns it off.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/78bd2811-5c02-4947-9737-3ba85d58a990"><img src="https://github.com/user-attachments/assets/6704ff07-fc2f-41d4-83d7-e90979d56887" alt="The menu of a right-click on a task, with the priorities beside it" width="720"></picture>

- **Duplicate a task or an automation**: from its screen or a right-click. A new automation opens filled in, and nothing is made until you save.

### Answers
- **Maps with streets**: ask for the cafés of a district or a walk between three museums, and the answer shows them on a map you can move and zoom, with their addresses.
  The streets show once you press "See the streets", because they come from OpenFreeMap, a free service outside your server; your device remembers your choice.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/a661e1e0-d04a-4b12-b538-238165ee5ff3"><img src="https://github.com/user-attachments/assets/38dd555c-d400-41d0-a358-faed963d71df" alt="A walk of four stops on a map with streets, in an answer" width="720"></picture>

- **Real places**: the assistant looks for addresses, shops and sights in OpenStreetMap instead of guessing where they are.
- **Open a place or a whole way** in Google Maps, Apple Maps, Waze or OpenStreetMap, from the web and the phone app.
- **Bragnan reads the data that sites give**: the feed of a blog or a news site (RSS), and answers in JSON or XML, were refused as "not text". They are read like any page now, and the
  entries of a feed can be opened next.

### Pages
- **Ask Bragnan for a page where you make one**: on the web and on the phone, "New page" has a field where you say what you want to see on
  it, with three ideas to start from. You read the request before you send it.
  ([Pages](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/ad3ad98d-64e0-4334-84ef-6dd202cc9028"><img src="https://github.com/user-attachments/assets/bbe537ce-ad10-45a9-bfea-344ca1504f1f" alt="The form of a new page, with a field to ask Bragnan for it" width="720"></picture>

- **An empty page looks like one**: its small picture is a frame with a plus, and no longer a plain coloured rectangle.
- **Your files on your pages**: the explorer itself, open on the folder you choose or on the last one, and shortcuts to a file or a folder.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/bd32b019-c529-4bd2-97dd-d700722605b2"><img src="https://github.com/user-attachments/assets/1e2b1c46-9f94-4d5b-9727-27448da1e7e8" alt="The files and a shortcut to one, on a page" width="720"></picture>

### Widgets that work together
- **Data that the widgets of your pages share**: a number of guests, a date, a town, a budget. Write it once in **Settings → Data** of a page, and every widget that uses it
  follows at once, on your other pages and devices too.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/46f8b9e1-b34f-404a-92e9-c3dc5861ba2e"><img src="https://github.com/user-attachments/assets/2ea11d33-ed7c-402b-a23a-d0969ecc284a" alt="The page of a party: the number of guests moves, and the total and the list follow" width="720"></picture>

- **Computed by itself**: a value can come from a formula (`guests * price + 120`) or from a table (its rows, or the total of a column).
- **In every widget that can use it**: a **Data** widget with sliders, lists and dates; `{{guests}}` in a note or a title; the weather of a town; a countdown to a day; only the rows of a
  table that match; the formulas and sliders of a pinned answer.
- **Bragnan changes it for you**: "we will be 30 at the party" changes one number, and every widget follows. When others see the page, it asks you first.
- **Settings of a page in one window**: its name and looks, its data, and who sees it.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/6fa45c3c-39e5-4ae5-9512-8e18a17f85d8"><img src="https://github.com/user-attachments/assets/14f66f19-d9f6-4b68-9190-7ce08aecf724" alt="The settings of a page: its data, each with its value and where it is used" width="720"></picture>

### Automations
- **An automation finishes its work at a better time**: it can write a message at two in the morning and send it at nine, by itself, with the permissions
  that it already has. What waits is in its history and in the calendar, with what is left to do, and you start it now or cancel it. In a terminal:
  `bragnan automations later`. ([Finishing later](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#finishing-later))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4a752de1-60b9-429a-8cde-2851a9afb0f8"><img src="https://github.com/user-attachments/assets/ede101c9-7b18-4d61-a59f-517708e8c3a8" alt="The history of an automation: what waits for its time, with what is left to do" width="720"></picture>

- **What an automation finds is never lost**: when it finds something after its last wake of the day, while Bragnan is busy, or once the budget of the month
  is spent, Bragnan works on it as soon as it can, instead of forgetting it. **Retry** after a failure works on the same finding too.

### Shared spaces, by asking
- **Ask Bragnan to set up a space for several people**: "make a space for the book club, invite sam@example.org, and put a table of the books in it". It makes the space, invites people, changes
  a role or removes somebody. ([Your spaces](https://github.com/ndnci/bragnan/blob/main/docs/guide/profile-and-spaces.md#ask-bragnan-to-do-it))
- **You decide who gets in**: Bragnan shows you each name and each role first, every time, even where you accept everything beforehand.
- A new table can be made in a shared space, and the list of tables says which ones are shared.

### Everything follows, everywhere
- **What changes comes by itself, for the rest too**: tasks, files, calendar, birthdays, reminders, health, goals, bank accounts and spending. Tick a task on your
  phone and the page open on your computer follows, as tables and the inbox did already.
- **What you are typing stays**: when a task or a file changes elsewhere while you are changing it, what you wrote is kept, and Bragnan tells you. Two people
  who change different things of the same task both keep their change.
- **On the phone, a text you are writing in a file is no longer replaced** when the file changes elsewhere.

### The terminal of your server
- **Send it files**: press *Send a file*, drop them on the terminal, or paste a picture. They land in the folder you are in, and their path is
  written on the command line. On a phone, it takes your photos, a picture you take now, or your files.
  ([Terminal of the server](https://github.com/ndnci/bragnan/blob/main/docs/operations/server-terminal.md#sending-files))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/0a209e21-da8e-4fbf-b12d-dd1fd8db1887"><img src="https://github.com/user-attachments/assets/48a68ad8-6fea-4a29-91c7-09df8ae6b0cb" alt="The terminal of the server, with a file on its way to it" width="720"></picture>

- **The terminal asks for the code itself**, as `sudo` does, and the code is then good for an hour. An administrator chooses another duration, or a code for
  each terminal.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/354bdc15-7380-4707-a822-7b3eaa8e1c6d"><img src="https://github.com/user-attachments/assets/ea3199ba-4e7e-4aab-9bd5-13e54aa62ae1" alt="The terminal asks for the code itself, on a line of its own" width="720"></picture>

- Ctrl+V pastes in it.
- **What you type as soon as a terminal of the server opens is no longer lost**: the first words could disappear while the shell was starting.

### Administration
- **Installations show where they are**: a science kit opens a window with what its installation writes, line by line, as it happens. Close it and the installation
  goes on; open it again from the kit, also to read why one failed. The images of the code sandbox (browser, workshop, apps in Rust) have a progress bar with
  what was received so far, on this server and on your other machines.
  ([Science kits](https://docs.bragnan.com/operations/kits))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/f1b1d425-658e-498b-8c2d-f823f06967b7"><img src="https://github.com/user-attachments/assets/01c7b4c8-87ac-48da-b257-7c7ab062ae27" alt="The installation of a science kit, with what it writes as it happens" width="720"></picture>

- **The administration asks for your password when it needs it**: ten minutes after you signed in, a change that asks for it could be refused without a word
  when its page was already open. The field now comes by itself, and nothing you wrote is lost.
- **The memory of each part is said in full**: what it takes at rest, the most it can take, and what that depends on. The speech of the server takes about 75 MB
  while nobody speaks, not 2 GB.
- **What is off says how to turn it on**: an administrator gets a button that opens the right screen, and anybody else asks the administrators from there.

### Your home screen
- **The page no longer goes down with the sphere**: when a phone or a computer took its graphics back just as the sphere was being made, "This page couldn't load" was shown
  instead of Bragnan. The sphere is made again, and the page stays.

## 0.32.1 — 2026-12-31

### Bragnan on your phone, from the browser
- **Fixed:** on iPhones and iPads since iOS 27, dictation worked once, then stayed on "Waiting for the microphone". The recognition of the device has a fault.
  When your server has the voice service, Bragnan now listens by itself on these devices. Without it, the message says what to do.
  ([Voice](https://docs.bragnan.com/operations/voice))
- **Fixed:** with the voice service of your server, a dictation of more than half a minute could end in an error, and everything you had said was
  lost. A long dictation is now sent in pieces and written down while you speak. A piece that fails is sent again by itself, in smaller parts, and
  if the server still does not answer, the recording is kept on your device with **Try again**.
- **Fixed:** the sphere could be missing from the home screen when you came back to the app. It is drawn again.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/efa406a9-7bf6-4c3e-aec3-2a598284a16e"><img src="https://github.com/user-attachments/assets/1bb2d2c7-0f5c-4e1a-8ff9-a5899a424f61" alt="What you said is kept when the server does not answer, with a button to try again" width="720"></picture>

### Faster answers
- **Fixed:** a long search could take twice the time it needed. Bragnan wrote pages of notes for itself on the way, and one of its helpers
  could start only after the others were done. The notes are now short, and the helpers work at the same time.
- **Fixed:** a request stopped at its limit of tokens much too soon, because the same text was counted again at each step. What the
  model had already read now counts for a tenth.
- **Fixed:** a [deep research](https://docs.bragnan.com/guide/deep-research) could have less room than an ordinary request, when an administrator
  had raised only the limits of the ordinary ones. It never has less now.
- **Fixed:** in an answer that just fits its card, a button could slip away under the click. The card no longer scrolls when all of it shows.

## 0.32.0 — 2026-12-31

### Your assistant
- **Paste an address of your Bragnan**, such as the one of a vault item, a task or a file, and it knows what it is: its name, its state and what uses it. It never
  reads the password or the key behind it.
- **It deletes what you ask it to**: vault items, automations, tables and columns, pages, people, skills, packs, apps, several at once. You first see each name, what
  uses it and whether it can come back, and you answer; for a vault item, always. Files and folders go to the trash.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/91f9d531-05e3-4243-9589-e8392885d29b"><img src="https://github.com/user-attachments/assets/019f3922-f3ea-48db-856b-dd93e0393e7d" alt="The question before a deletion: each name, what uses it, and whether it can come back" width="720"></picture>

- It can remove an alias or a temporary address too.

### A new address, without losing anything
- **When you change the main domain, Bragnan lists everything that knows the old one**: Google, Microsoft, your chat apps, your webhooks, your passkeys… with the
  exact address to give each service, and a button to copy it. ([Domains](https://github.com/ndnci/bragnan/blob/main/docs/operations/domains.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/c57697ee-680f-416e-b675-c3e0dcadc07f"><img src="https://github.com/user-attachments/assets/97c8e6b5-a505-41dd-a2a2-9f3f7c95bfb7" alt="After a change of main domain: what still knows the old address, with the new one to copy" width="720"></picture>

- **The old domain goes on working** for the services and the devices that call it. Until now, what they sent there was lost. Bragnan shows which ones still use it.
- **Bragnan does what it can by itself**: GitHub, Telegram, Viber and Zalo get the new address, and your computers follow it.

### Email
- **Your assistant sorts your mail**: ask it to archive the newsletters of the month, put emails in the trash, move them to a folder, or mark them as read, up to fifty at once.
  You see the sender and the subject of each before any of them moves, and nothing is deleted for good. ([Email](https://github.com/ndnci/bragnan/blob/main/docs/guide/email.md#sorting-your-mail))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/c4c292d8-face-48f4-8b53-b5412e5fb939"><img src="https://github.com/user-attachments/assets/e97209e8-7d2a-49f1-9119-11c70fb9261e" alt="The question before emails are archived: the sender and the subject of each" width="720"></picture>

### Pages
- **Put a picture behind a page**: one of the free photos that come with Bragnan (the sea, a city, flowers, the stars…), one of your files, or one from
  your device. It fills the page, is seen whole or is repeated, blurred if you like, and fades as much as you want. Whoever sees the page sees the picture, and does
  not get the file.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/68245991-9ae0-4f9e-b9ec-7bb3433b53ab"><img src="https://github.com/user-attachments/assets/28705f04-191a-4d00-9717-c6a9a1b4ac0c" alt="A page about a trip, with a photo of Lisbon behind its widgets" width="720"></picture>

### The server on a page
- **Two widgets for administrators**: *Server* shows its processor, memory and disk, and what its checks found; *Terminal* holds a terminal of the server, which
  asks for the same code and closes the same way as the one in Administration. ([Pages](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/71b5c683-c975-447e-aaf8-5e14b86cd7a8"><img src="https://github.com/user-attachments/assets/320d216d-0a14-4f32-91e9-3c51439b5aac" alt="A page with the server and its terminal as widgets" width="720"></picture>

- Nobody else sees them in the list of widgets, nor anything of the server on a page shared with them.

### Pages with others
- **Share a page**: invite people of your instance, or a shared space, to see it or to change it with you. You take it back when you want.
- **Put a page on the web**: an address that anyone opens without an account, with a password and a last day if you want them. You see
  before what everyone would see, and your email, your bank, your health and the box to ask Bragnan are never on it. Off until an administrator
  turns it on.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4ef91fe4-2541-405f-ba1c-add3d80a7f71"><img src="https://github.com/user-attachments/assets/f6ec9a63-d1fa-46f0-b66d-d465613a7428" alt="Putting a page on the web: what visitors see, what stays out, its own domain, a password and a last day" width="720"></picture>

- **Give a page its own domain**, such as `menu.example.com`: an administrator adds the domain and keeps it for pages, and you pick it in the window of the page.
  ([Domains](https://github.com/ndnci/bragnan/blob/main/docs/operations/domains.md#a-domain-for-one-page))

### Sign-in security
- **A page for it**, in Administration, Members: how many wrong passwords are accepted and how long the wait is, who is held back now with a button to let them in, and how
  many accounts have a second step.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4ce58e45-44ad-4c7a-a4d1-3c519d2bb0b2"><img src="https://github.com/user-attachments/assets/b5a03dac-90df-4992-8ad5-e7bce74edebd" alt="Administration, Members: how the sign-in is protected, and who is held back now" width="720"></picture>

- **A check against robots**, off by default. Bragnan's own asks nobody outside and there is nothing to click. Cloudflare Turnstile, hCaptcha, Google reCAPTCHA and
  Friendly Captcha are there too. A service is saved only once it worked in front of you, and Bragnan's own replaces it while it does not answer.
  ([Sign-in security](https://github.com/ndnci/bragnan/blob/main/docs/operations/sign-in-security.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/677b462a-4393-4b69-911a-271fd4fcf1ad"><img src="https://github.com/user-attachments/assets/ee5b12f0-5a02-4561-9109-8d937ac56eb3" alt="The checks against robots to choose from" width="720"></picture>

- **Nobody can keep you out any more by typing your email**: a browser that signed in before is counted apart from strangers. For the others, each wait is twice as long as the one before.
- The sign-in page says how many minutes are left before the next try.
- **The activity log says every action in words**: 29 of them, such as taking control of the browser or sending an email, were only "Another action".

### A terminal of your server
- **Open a terminal of the server in Administration**, on your computer or your phone, to repair something without leaving Bragnan. It is off until you turn
  it on in Features, and until you run one command on the server, which shows a QR code for your authenticator app.
  ([Terminal of the server](https://github.com/ndnci/bragnan/blob/main/docs/operations/server-terminal.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/5656b9b3-6786-4fd2-b90b-83e548b57251"><img src="https://github.com/user-attachments/assets/8f26ca71-bd22-4ed4-91ab-d0b19b9f1efa" alt="The terminal of the server in Administration, after its code was typed" width="720"></picture>

- **Each terminal asks for a code**, closes by itself, and is told to everybody in charge of the server. Your assistant cannot open it, type in it or read it.

### Other services tell Bragnan
- **GitHub, Stripe and the services that follow Standard Webhooks can start an automation**, each with its own signature: choose the service, copy the address, and
  Bragnan says what to do on the other side. ([Webhooks](https://github.com/ndnci/bragnan/blob/main/docs/guide/webhooks.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/5d47eab4-2cc9-4e8e-9bfd-609b93045456"><img src="https://github.com/user-attachments/assets/3b96b62f-64e5-4f97-b979-b041f48e089b" alt="An automation started by a webhook: the service that calls, the address to give it, and its last calls" width="720"></picture>

- **A service that signs nothing** (a form, a connected home, a monitor) gets a secret address of its own.
- **Try it** without waiting for the service, and see the last calls: what arrived, what was refused, and what to do about it.

### Without Docker, and without containers
- **Bragnan installs as services of your machine** with `--engine none`: nothing to install first, not even PostgreSQL. Updates, backups and settings
  work the same, from the app, and so does going back to the version of a backup. It suits a small machine of its own, such as a Proxmox container.
  ([Without containers](https://github.com/ndnci/bragnan/blob/main/docs/operations/without-containers.md))
- What has to be kept apart from your machine, the programs of your assistant and its browser, still runs in containers, with Podman. Without it, they stay off.

## 0.31.0 — 2026-12-31

### Pages
- **Fixed:** on a phone, a countdown or a timer on a page is seen whole.

### Updates
- **See what changes in a version, not only read it**: in Administration, Updates, the notes of a version show pictures of what is new, and the screen before and after
  when it changed. An arrow or a frame points at what matters, in the light or the dark colours you use, and one press shows a picture on the whole screen.
  ([Updating](https://github.com/ndnci/bragnan/blob/main/docs/operations/updates.md))

  | Before | After |
  | --- | --- |
  | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/807b56f5-6289-4f37-b34e-054fd508c6ea"><img src="https://github.com/user-attachments/assets/3dfef8ab-dcf8-4c81-8682-e0d0bdb7f356" alt="The notes of a version" width="340"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/00950a43-9f4b-42ee-b736-fc19ec06f4dc"><img src="https://github.com/user-attachments/assets/b3a57cab-5c46-4d0a-889a-b1fe240e6dd9" alt="The notes of a version" width="340"></picture> |

- Your server reads these pictures only when an administrator opens the notes, checks them against the signed list of versions, and keeps none on its disk.

## 0.30.0 — 2026-12-31

### Pages
- **Pages of your own**, on the other side of the home screen: put on them what you want to see at a glance, such as your day, your tasks, your messages, a table, an
  app, a note, or a view of an answer that stays up to date. One button, or Alt+P, goes from one side to the other.
  ([Pages](https://github.com/ndnci/bragnan/blob/main/docs/guide/pages.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/45ec6efc-10ec-41a1-9960-7965e39adef5"><img src="https://github.com/user-attachments/assets/a3f07056-4ae5-48e6-8e17-d9875bfa980f" alt="A page with a question to ask, the time, what waits, the calendar and the tasks" width="720"></picture>

- **All your pages at once**, as cards with a small picture of each, and a search.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/3b74025d-7a89-49ac-8e61-93b0698a2989"><img src="https://github.com/user-attachments/assets/51e6b80d-c9b0-4e99-a5a4-538db8c213bd" alt="All the pages as cards, each with a small picture of its widgets" width="720"></picture>

- **Open Bragnan on one of them**: from the menu of its card, "Open this page first". The home screen stays one press away, and takes its place
  back when you want.
- **You arrange them** by dragging and resizing, or you ask Bragnan: "make me a page for the trip". Under a view of an answer, a button puts it on a page.
- **Widgets for what you look at most**: calendar, month, tasks, unread email, last requests, recent files, reminders, birthdays, goals, weather, shortcuts, countdown, timer,
  picture, spending, health, bank accounts and more.
- **Ask Bragnan from a page**, with the same box as on the home screen: files, paste, commands. The answer is written there, and opens large when you want.
- On your phone too, in the app and in the browser, and in the terminal with `bragnan pages`.
- The weather comes from Open-Meteo, asked by your server. An administrator can turn it off, which a company has to do or pay for: its free service is for
  uses that are not commercial.

### Goals
- **Goal in the message box**: in the + menu, or with `/goal`, your message becomes a goal. Bragnan goes on by itself in the same conversation, turn after turn, checks
  after each one, and tells you when it is reached. On the web, on the phone and in the terminal.
  ([Goals](https://github.com/ndnci/bragnan/blob/main/docs/guide/goals.md))
- **On the phone**, a goal is under its answer as on the web: where it stands, its latest turn, and buttons to hold it, let it go on or give it up.
- After an answer that did only a part of long work, Bragnan can offer to keep at it until it is done.

### What every request starts with
- **Choose once what you tick each time**: more thinking, a deep research, a check of the answer, a budget and a time. Choose them in the **+**, then **Keep for the
  next ones**, or in My Bragnan. The message box shows them before you send, and a cross takes one away for this message.
  ([What every request starts with](https://github.com/ndnci/bragnan/blob/main/docs/guide/usual-options.md))
- Your chat apps, your commands by email and the terminal follow them. `/plain` sends one message without them.

### Vault
- **Add your own fields to an item**, under the name you choose: a client secret beside a client ID, the customer number of your bank. One item is enough where it took
  two. Your assistant can use them without seeing them, in a call, in a header of an API or on a sign-in page.
- **Duplicate an item**: a new one opens filled in from it, you change what differs, and save.
- **Imports keep the custom fields** of Bitwarden, 1Password and Proton Pass, which were left out until now. Exports write them too.
- Changing the key of an API no longer erases what you had written beside it in the vault.

### Going back to the version before
- **Going back after an update works again.** The app said to restore the backup, then to start the earlier version: that version then refused the data,
  already changed by the newer one. Nothing was lost, but nobody could go back.
- **A button does it**: "Go back to …" in Administration, Updates puts back the backup made before the update together with its version. If it does not
  start, what you have now comes back by itself. ([Going back](https://github.com/ndnci/bragnan/blob/main/docs/operations/updates.md#going-back))
- Updates no longer shows an update as failed when that version runs.

### Answers
- **The steps above an answer can be read again**: on a computer, pressing "Worked for 6 minutes" above a long answer opened an empty space. They keep the room they need, and
  the answer scrolls in what is left.

### Email
- Searching a mailbox no longer counts a message twice when it was marked as read at the same moment.

### Documentation
- **[Get started](https://docs.bragnan.com/guide/quickstart) begins with where you want to install Bragnan**: a server, your own computer, a platform such
  as Coolify, or one container, with when to choose each. The page of the single container says how to use it with Podman.

## 0.29.1 — 2026-12-30

### What waits for you
- **Allow in all my automations**: allow an action in every automation, those to come included. In your own requests, Bragnan still asks.

### Setting up other services
- **Your assistant knows the address of your Bragnan.** When another service asks for the address of your app or where to come back after a sign-in, it gives
  yours. It used to give the site of the project.
- **Sign in on the page of a service** to connect its API. X is ready-made: register an app there once, paste its ID and its secret, press "Save and sign in".
  Bragnan renews the access by itself. Your assistant no longer writes such a sign-in link by hand, which could not work. Any other service of this kind (OAuth 2) can be described by hand.
  ([Connect an API](https://github.com/ndnci/bragnan/blob/main/docs/guide/apis.md))
- Removing a mail account, an API or an MCP server takes its account out of "Connected accounts" at once, without opening the page again, and the other way round.

## 0.29.0 — 2026-12-30

### Your home screen
- **The answer stays in sight while it is written**: in a thread and on a phone, what Bragnan did on the way folds by itself, and opens with a press. Older
  messages that are read above it no longer push it off the screen.
- **More room to read**: the steps are above the answer when the sphere is beside it, the sphere no longer grows back at the end, and the button that goes to
  the end no longer covers the middle of the text.
- On a phone, your question looks the same in every arrangement, with its menu beside it.
- "Workbench, in one piece" is gone, because nobody could tell it from the workbench. If you had it, you now have the workbench.

### Your colour
- **Choose the colour of Bragnan** among ten, in My Bragnan: the buttons, the links and the sphere take it, everywhere you are signed in. What says "done", "careful"
  or "failed" keeps its own colour.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/6ea753d8-ed23-4a8d-9c9a-ad1768c61786"><img src="https://github.com/user-attachments/assets/1667a445-a75a-41ff-ba62-073ea7cfeb79" alt="The ten colours in My Bragnan, with teal chosen" width="720"></picture>

- Those who run an instance choose the one everybody starts with, which is also the one of the page to sign in.

### A home screen you make yourself
- **Customise your home screen**: the first card of the arrangements opens an editor where you choose one answer or the whole conversation, the sphere and its size,
  where your requests and the message box are, how wide and how large the text is, and more. You drag the parts to their places, and the real screen shows the result beside.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/cabfd22a-87f2-45da-89c1-fa30a9e3d0b6"><img src="https://github.com/user-attachments/assets/4e9bac2a-22df-4b4b-8a86-2aaf1e765f50" alt="The editor of the home screen, with the result beside the choices" width="720"></picture>

- **Whole answers in the page**, as in a messenger, if you prefer them to a card that scrolls.
- **Keep several**, with a name each, and go from one to the other. Two that would be the same are never kept twice. A phone has choices of its own.
- Those who run an instance make the one everybody starts with, in the same editor.

### What waits for you
- **An automation that waits for you says its name**, what it stopped before, and opens the right request. It said "Your approval is needed", with a link to the home
  page.
- **Allow at every run**: allow an action in one automation for good, and nowhere else. "Until this request ends" was for one run, so the same question came back every
  morning. The button is on the card, in the inbox, on the phone and in the terminal.
- **Fewer reminders**: what waits is said again in one message, even when it was asked an hour apart.
- **A choice in the arrow of "Allow" is no longer lost in the inbox.** Pressing it could close the inbox without answering, unless the click was very short.

### Podman instead of Docker
- **Bragnan installs on Podman**, which comes with Debian, Ubuntu and others: the installer takes it when it is there and Docker is not, or with
  `--engine podman`. The same images, updates and backups, and the programs of your assistant stay under gVisor.
  ([Podman](https://github.com/ndnci/bragnan/blob/main/docs/operations/podman.md))
- **A program that starts too many others** is said to have been stopped. Under gVisor, Bragnan said that the sandbox itself had failed.

### Administration
- Each optional part of the server (antivirus, voice, local models, sandbox, search engine…) has its icon, in the list of the parts and in the memory of
  each service.

## 0.28.0 — 2026-12-30

### Commands in the message box
- **Write / at the beginning of a message** and Bragnan shows what you can do: a private conversation, a deep research, an urgent request, a budget, another
  model… each with its icon and what it does. On the web and on the phone, with the keyboard or a finger.
  ([Commands](https://github.com/ndnci/bragnan/blob/main/docs/guide/commands.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/414f02f7-e637-4f84-992f-c1862778a0ad"><img src="https://github.com/user-attachments/assets/c46685c7-9e6f-48fa-9e4a-7f7775b46f0e" alt="The commands shown above the message box after a slash" width="720"></picture>

- A word does the same thing in the terminal, and in your chat apps for those that exist there. `/budget` is new in `bragnan chat`.

### Your memory, looked after at night
- **Bragnan reads your day again at night** and remembers what it had missed: a move, a new job, a date that counts. You find each thing at the top of
  Memory with your own words, and take it back for 30 days. What is most private, such as your health, always asks you first. Private conversations are
  never read. ([Reading your day again](https://github.com/ndnci/bragnan/blob/main/docs/guide/memory-at-night.md))
- **You choose**: remember, ask you, or never read again. It has a limit of its own, 0.20 a day at the start, and uses your light model when you have one.
- **Your memory is tidied every night** instead of every week, or as often as you choose.

### Instructions of a topic
- **A topic can have its own instructions**: "answer in English", "prices without tax", "never search the web here". It can also have its own model, files to
  refer to, and tools that Bragnan does without there. It is still the same assistant, with the same memory.
  ([Instructions of a topic](https://github.com/ndnci/bragnan/blob/main/docs/guide/topic-instructions.md))
- **Say it, or write it**: "in this topic, always answer in short sentences" is enough, and Bragnan shows you the text first. You also find them on the label
  of the topic, above the message box, and in Memory.
- **Shared spaces have theirs**, written by those who manage the space and read by every member.

### Updates and the server
- **A Bragnan installed on Windows updates itself from the app again.** The check made before an update looked for a part of the system where it cannot be, and
  refused. Nothing to repair by hand: update from the app as usual.
- **When an update is refused, the reason is said**, in the window itself, instead of "1 problem(s) above".
- **What the installer says looks like a terminal**, dark in both themes, with its colours, a button to copy it, and all of it instead of the last lines. The output of your
  scripts and of the apps that Bragnan writes too.

### Models
- **A Vercel Token Pass is shown as a part used, not in dollars.** Its credit is not money: with some models it covers up to twenty times what the number said.

## 0.27.0 — 2026-12-30

### Long requests, much faster
- **A long request ends several times sooner, and without stopping on the way.** The same question about a family trip, with the same model, went from 62
  to 18 minutes, from four stops to none, and cost a third, in one trial before and one after. Helpers give what they have after eight minutes, pages are read at the same time, and a deep
  research aims for a whole answer in fifteen minutes. ([What was measured](https://github.com/ndnci/bragnan/blob/main/docs/architecture/adr/0249-going-on-from-the-work-that-was-left.md))
- **"Go on" goes on.** Bragnan is given what it had found when it stopped, instead of searching for it again.
- **It no longer asks you to allow an address that it guessed**: it looks for the page first.

### Your automations in the morning brief
- **The morning brief can tell what your other automations find**: one message and one request to pay, instead of one each. A list on its screen takes those
  that come at the same time, or within one, two or three hours, and a button on the card of each one puts it there or takes it out. At first it takes none.
  ([Told in the morning brief](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#told-in-the-morning-brief))
- **Bragnan proposes it** when an automation comes within an hour of the brief. It knows it from the times, without asking a model, and you answer once.
- **Each automation says how it does**: how many runs of the last 30 days were done, stopped at a limit or failed.

### Your model providers
- **Put your providers in the order you want**, with two arrows on each card. The first that is on and answers is used; when it has no money left or
  does not answer, Bragnan goes on with the next one. Administrators do the same for those lent to everyone.
  ([The order of your providers](https://github.com/ndnci/bragnan/blob/main/docs/guide/models.md))
- **See what is left at the services that say it**: your credit, how much of each limit is used and when it starts again, on the card of the provider. A service
  that does not say it shows nothing, and an empty account says so in red.
- **Bragnan no longer stops at "I cannot make pictures".** When none of your services makes pictures, videos, music, sounds or a voice, a card
  says which ones do. An administrator goes straight to the screen that adds one; anyone else asks the administrators, and is told when it is ready.

### The steps of a request, in your language
- **What each step did is written in your language**: "Searched the web: 8 results" was in English for everybody, as were some 360 other sentences. Requests
  done before keep the words they had.
- **What the model thinks in another language is one line** that opens with a press, on the web and on the phone. Models often think in English, whatever you speak.
  ([While it works](https://github.com/ndnci/bragnan/blob/main/docs/guide/answers.md#while-it-works))

### Answers and a home screen that can be read
- **Fixed:** in a window of medium width, a long answer covered half of the lines above it, "Worked for 5 minutes" and "What it shared on the way".
- **Fixed:** on a computer, an answer had almost no room while it was written when what Bragnan does was open above it. That now folds to its first line as long as the
  answer needs the room.

### Pairing your phone
- **Fixed:** a pairing link that opens the phone app shows the address it leads to and waits for you to accept. Before, it connected the phone at once.

### The app for computers
- **Security:** on Linux, one message of another program could stop the app from hearing the others, or use up its memory (RUSTSEC-2026-0740).

## 0.26.0 — 2026-12-29

### Bragnan on your own computer
- **The app for computers installs Bragnan on your PC**, with no server and no command: open it, choose **Install Bragnan on this computer**, tick what you want.
  On Windows it prepares the Linux it needs, goes on by itself after the restart, and keeps Bragnan on while the PC is. On Linux it asks for your password
  once. On a Mac it is on trial. ([Bragnan on your computer](https://github.com/ndnci/bragnan/blob/main/docs/guide/desktop.md#install-bragnan-itself-on-this-computer))
- From the same window: an address for your phone through Tailscale, a copy of everything in one file, and a clean removal.
- **My computers marks the one you are on**, and says when the app is there already instead of proposing to download it again.
- **The installer for Windows speaks your language**, 21 of the 22 of Bragnan (English in Azerbaijani, which it does not know), and has its colours.

### Bragnan on your phone, from the browser
- **Bragnan opens without a connection.** Added to the home screen of your phone, it now opens at once from the device, and shows what it kept: your
  latest requests and their answers, tasks, notifications, calendar and the names of your files. Never your vault, your bank, your health data or your
  private requests, and signing out erases it all. A switch in **My Bragnan → Profile** changes it on each device; it is off in a browser tab.
  ([On your phone](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md))
- **The app opens faster**, most of all on a phone and on a slow connection. All its texts came again inside the page each time it was
  opened, about 240 KB, and the page is 30 times lighter without them; your browser now keeps them until the next version.
  What you type before the page is ready counts, and a form sent too early goes as soon as it is.
- **Fixed:** dictating sometimes recorded nothing on a phone. When the finger stayed a little on the microphone and left before it was open,
  Bragnan took it for the end. Now letting go ends it only when you held the button while it was listening.
- **When the microphone does not open, or nothing is understood, Bragnan says so** and offers to start again, with what you had already said.
  It used to wait without a word. What you said is also kept when you leave the app, when a call comes, or when the browser never says that it ended.

### Answers and a home screen that can be read
- **Fixed:** the tabs, cards or pictures of a long answer could show as code (`view:tabs`, brackets and quotes), most of all when you asked Bragnan to give
  what it had. Bragnan now puts right by itself what was written wrong, without your model, and what no longer fits in tabs is shown as text and tables.
  Answers you already have are repaired too when you open them.
- **Fixed:** on the home screen, the name of the topic, the steps of a request, what it shared on the way and a few buttons had nothing behind them: a sphere
  going by made them unreadable. Everything written there now has a background, in light and dark, on a phone, on a
  computer and in the phone app.
- **Fixed:** about twenty names and sentences began without their capital letter in nine languages, such as "e-mail" in the French morning brief.
- **Check before answering says what it is doing**: one line, "Checking its answer before you see it", instead of a list of points that nobody could place.
  Press it to read what it is for and what Bragnan understood of your request.
- **What a request shared on the way folds away once it is over**, under its name, as its work does: the answer has the room.

### Shorter menus, and features you choose
- **The menus are much shorter.** What goes together is now one entry with pages of its own, for example storage and online drives. My Bragnan goes from 31 entries to 18, and
  Administration from 27 to 12. Every link you kept still works.
- **What is off is no longer in the menus.** Training, GitHub, local models, science kits, ways out, virtual cards, single sign-on and roles of your
  own each have a switch in **Administration → Features**, and are off on a new instance. If you already use one, it stays on.
- **My Bragnan has a Features page too.** Everybody sees what this Bragnan can do, hides what they do not use from their own menus, and asks
  the administrators to turn something on or off, with a reason.
  ([Features](https://github.com/ndnci/bragnan/blob/main/docs/guide/choosing-features.md))
- **Search with Bragnan.** You do not know what a thing is called? In the search (Ctrl K), say it in your own words: Bragnan looks in the screens, the settings
  and what you have, and gives you links.

### Automations that end their work
- **An automation and your morning brief no longer stop at the limits of one request**: they go on by themselves, as often as the instance allows. Your
  budgets still stop them. **Go past the limits of one request**, in their settings, turns it off.
  ([Past the limits](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#past-the-limits-of-one-request))
- **When one is stopped all the same, you get what it found**, why it stopped, and a button to its request to ask for the rest. It was a single
  sentence in English. The history says which limit it was.
- **The history of an automation is a list, no longer a wide table.** On a phone, its buttons were outside of the screen.
- **Fixed:** the messages of Bragnan showed `##` and `**` in Telegram, in the other chat apps and in the inbox. They have their titles, lists and links now;
  an email, a digest and a push have the words alone.
- **Fixed:** a message of an automation no longer says its name twice, and one that failed, that spent its budget or that is on hold says so in a sentence
  instead of a code.

### Answering in your own words
- **When Bragnan waits for you, write what you want instead of pressing a button.** What waits is not done, its card goes, and the request goes on with your
  message, on the web, on your phone, in the terminal (`m`) and in the chat apps. A message never allows anything, not even "yes": only the button does.
  ([Answering in your own words](https://github.com/ndnci/bragnan/blob/main/docs/guide/autonomy.md#answering-in-your-own-words))
- **What you write while Bragnan works stays in sight**, at its place among what it did. It was kept, and shown nowhere.
- **Fixed:** on the phone, what waited for your answer could stay hidden under the steps of the request. It now comes into sight by itself, and "Waiting for
  your answer" leads back to it.
- **Fixed:** when a request stopped before its end, the phone app did not show the answers it offers to go on. They are buttons there too now.

### The phone app works like the web app
- **One button with its choices instead of a wall of buttons.** Allowing an action, sending a message another way, copying an answer or proposing a
  change use the same drop-downs, icons and quiet refusals as Bragnan in a browser on a phone.
- **An answer keeps its title and its menu** (text, picture, save, share link), with its steps, its app and everything about the request one press away.
- **Tasks**: a row opens the task, the box ticks it, late ones are in red, with their priority and labels. **Files**: the path, an icon for each type, a
  search, favorites, the trash and new folders. **Inbox**: icons, unread in bold, and what each message is about opens with a press.
- **Backups, ways out, tables, comments, memory and imports** follow the same layout as on the web.

### The Android app, to download
- **Each version now has the Android app as a file on GitHub**, `bragnan-android.apk`, for who does not use Google Play. It is always signed with the same
  key, so the next one installs over it and your phone stays paired.
  ([Installing the app](https://github.com/ndnci/bragnan/blob/main/docs/operations/mobile.md#installing-the-app))

### Moving in from another assistant
- **Bragnan proposes what it can do itself.** Your other assistant used a calendar elsewhere, Notion, a to-do service or keys written in a file: under
  the list of what was found, cards say what Bragnan would do here instead, what changes for you, and what to know first. Tick what you want: it
  does it after the import, and writes on each card what became of it. Nothing is changed or deleted in the other service.
- **Your data comes too, not only the empty tables.** When a card is about a service such as Notion, it says whether your data can come: Bragnan looks
  for its key in what you import and tries it. If a key is missing or refused, a button lets you give one. Everything is then copied into your tables in the
  background, without using your model. You see the steps and the rows so far, it slows down when the service asks for it, and after an error it goes on from the
  last row, by itself or with a button. It works for any service with an API, at any time: ask "Copy my Projects base from Notion into a table".
  ([Copying from a connected service](https://github.com/ndnci/bragnan/blob/main/docs/guide/tables.md#copying-from-a-connected-service))
- **From a server (SSH)** has the mark *Recommended*, with the reason; for ChatGPT, Claude and others that only give a file, the mark is on the file.

### Your assistant's browser
- **Give a page a file while you drive.** When a site asks for a photo, a video or a document, the live view says which site wants it, and you choose it on your
  device or in your Files, 1 GB at most. It goes to that site, and is kept nowhere else. ([The browser](https://github.com/ndnci/bragnan/blob/main/docs/operations/sandbox.md))
- **Paste in the page**, a text of any length or files, or drop files on it. Pasting did nothing before.
- **Fixed:** in the browser extension, two choices made quickly for one site (what your assistant may do there, then where it asks you) could reach Bragnan in the
  wrong order, and My computers went on showing the older one. They are now sent one after the other, and again when one does not arrive.

### Understanding what a button does
- **The buttons whose name is not enough now say what they do**: rest on one, or touch it, to read what happens, what changes and what it costs. More
  than a hundred of them, from memory to domains, storage, models and goals.

### Reporting an offensive answer
- **On the phone, a flag under each answer reports it to who publishes the app**: a reason, a comment and the text of the answer if you want. All
  that is sent is shown first, and nothing says who you are or which instance you use. A build of your own gives its own address.
  ([Build variables](https://github.com/ndnci/bragnan/blob/main/docs/operations/mobile.md))

## 0.25.0 — 2026-12-29

### Better answers
- **Bragnan can check its answer before it gives it.** For a request with many conditions, such as a menu for a month without pork, choose **Check before
  answering** in the **+** beside your message. It writes down what you asked for in a few points, goes over its answer point by point, and corrects what does not
  fit before you see it. If something is still not right, it says so. It is slower and costs more, and Bragnan proposes it by itself when it would help.
  ([Check before answering](https://github.com/ndnci/bragnan/blob/main/docs/guide/answers.md#check-before-answering))
- **A thumb down under each answer** asks what is wrong, in a press or in your own words, and has the answer written again, checked if you like.

### Following what it does
- **You see what Bragnan does as it does it.** While a request works, its screen shows what the model thinks, a sentence that says what it looks for and
  why, and each action with what came out of it. Once the answer is there, all of it folds under "Worked for 2 minutes"; press it to read it again.
  On the web, on the phone and in the terminal. ([Answers](https://github.com/ndnci/bragnan/blob/main/docs/guide/answers.md#while-it-works))
- **The answer no longer starts, then stops.** A sentence written before an action used to sit in the card of the answer until the end. It now goes with the
  rest of the work, and the card holds the answer alone.
- An administrator can turn off what the model thinks, in Administration, Features.
- When a request reaches one of its limits, each button now says what it does before you press it.
- **An answer that waits for you says so at its top.** When a choice or a decision is further down a long answer, a line under its title says it, and leads there.
- **Fixed:** a long request that was over seemed to start again when you opened it: beyond 500 steps, its end came 15 seconds after the rest.

### Links and sources
- **Stay on a link of an answer to see where it leads**: the picture, the title, a few words and the true site. Several links one after another are now cards,
  two on a line on a computer, one on a phone. Your server reads the pages: the sites do not know that you read the answer. An administrator can turn it
  off in **Administration → Features**. ([Previews of links](https://github.com/ndnci/bragnan/blob/main/docs/guide/answers.md#previews-of-links))
- **The details of a request list its sources**: every page it opened, and what else its searches found.
- **The details of a request are easier to read**: what matters on the left, the map of its steps on the right, the rest below. What it cost and how long it worked
  are cards, with how much of its budget or of its time is used while it works.
- **Bragnan is on YouTube**: [@bragnan_official](https://www.youtube.com/@bragnan_official), in **My Bragnan → Support** beside the others.

### Your assistant's browser
- **Fixed:** when Bragnan asks you to do something in its browser, what to do stays in sight while you drive, with the button that gives control back. The window
  scrolled past both as soon as you took control, and again at each click.
- **Fixed:** what it asks you there was cut after 300 characters. It can now be a list of steps.

### When something is refused
- **Fixed:** a server of your own that asks for a key could not be added: **Administration → Models** now has a field for it, and **Add a key** on one that is
  there already. The address of a call (`…/v1/chat/completions`) is accepted too: Bragnan keeps where the calls start.
- **Fixed:** an action that failed could say nothing at all, when what was wrong had no field on the screen, or when a button had no words for it. Every refusal is
  now said, whatever the screen, in the app on your phone too.

### Models
- **If you use OpenRouter, it is now told that the requests come from Bragnan**: the project's name, its website and its category, the same for everybody, for
  a public page on the use of Bragnan as a whole. No personal data is in it. You can turn it off when you add OpenRouter, or on its card in **My Bragnan → Models**.
  ([What OpenRouter is told](https://github.com/ndnci/bragnan/blob/main/docs/guide/subscriptions.md#what-openrouter-is-told-of-bragnan))

### Bragnan on your own computer
- **The documentation says how to install Bragnan on a PC**: one page each for Windows, macOS and Linux beside the one for a server, with what is included or not,
  and what happens when the computer sleeps. ([Installing](https://github.com/ndnci/bragnan/blob/main/docs/operations/install.md))
- The installer recognises WSL, macOS and Git Bash, and says what to do there instead of stopping halfway.
- **Fixed:** the commands for a single container did not work as written in PowerShell, and the container did not come back after a restart.
- The menu of the documentation is sorted by subject, and the changelog is at the top of every page, at `/changelog`.

### Security
- **Every known flaw with a fix is repaired** in the libraries of Bragnan and in the programs of its images: the tunnels of the ways out (Tailscale
  and WireGuard) are now built with a repaired Go, and the browsers of the sandbox no longer carry npm.
- One stays for now: the archive reader inside npm, in the workshop only. npm cannot use the repaired one yet; it runs there in the sandbox.
- **Every published image is looked at for known flaws**, after each change and every week, not only the three main ones.

## 0.24.0 — 2026-12-28

### Automations
- **The program of an automation can use your workshop.** Until now it had one minute, no installed software, and could only keep a few notes. It
  can now use what is installed in your workshop, keep its own files from one run to another, and last up to 30 minutes. It cannot change your
  workshop, and you still approve it once, with the sites it reaches.
  ([Workshop](https://github.com/ndnci/bragnan/blob/main/docs/guide/workshop.md))

### Moving in from another assistant
- **Bragnan looks at what was found and says what it thinks of it**, in a short message above the list: whether it is fine as a whole, and what will not
  work here as it is. You still choose what to import.
- **It finishes the work after the import.** Scripts that the other assistant ran by itself only work on its own computer: Bragnan writes them again as
  automations here, puts right what does not work, and tells you what is left. You say yes to each one, and nothing is turned on before you say that the
  other assistant has stopped.
- **Over SSH, you now see the same list as with a file when Bragnan takes care of the server.** It used to import at once. It also asks the old assistant
  what it does, and finds one that runs in a Docker container.
- **You choose where the files go**, and can create a folder there. Each import has a folder of its own, with the name of the assistant, the date and the
  time, so that two of them never mix. A file that was already imported is not copied twice.
  ([Moving from another assistant](https://github.com/ndnci/bragnan/blob/main/docs/guide/import-from-another-assistant.md))

### Community
- **Bragnan is on Reddit, X and Facebook**, beside Discord: [r/bragnan](https://www.reddit.com/r/bragnan/), [@bragnan_](https://x.com/bragnan_) and
  [bragnan.agent](https://www.facebook.com/bragnan.agent). The links are in **My Bragnan → Support**, in the README and at the top of the documentation.

### APIs
- **Fixed:** a right key could be refused because it was sent the wrong way, with nothing to say so. Discord is one case: it wants `Bot` before the key of a bot.
  Bragnan now uses the right way for the services it knows. For a connection that already has this problem, press **Check** in **My Bragnan → APIs**: it is put
  right by itself. ([APIs](https://github.com/ndnci/bragnan/blob/main/docs/guide/apis.md))
- **Fixed:** **Check** could hide a refused key, until the next call failed again. It now reads the place that refused the key.
- **A header can take its value from your vault**, for an API that wants a second key. In **Edit → More options → Fixed headers**, type `@` and choose the item.
  Only the name of the item is kept: the value is put in when the call leaves, and your assistant never sees it.
  ([A second key, in a header](https://github.com/ndnci/bragnan/blob/main/docs/guide/apis.md#a-second-key-in-a-header))
- **Buttons such as "More options" show whether they are open**, with an arrow and a filled background.
- **Fixed:** the title and the explanation of a few fields, such as **Fixed headers**, had the font of code.

### Approvals
- **The choices of "Allow" are there after a doubt too.** When the second look found that an action may not be what you asked, you could only allow it once, again
  and again. The arrow now has the same answers as elsewhere: until this request ends, for an hour, or always. **My Bragnan → Permissions** lists them, to take back.
- **Allow everything for one request.** The same arrow has **Everything, whatever the action**: until this request ends, or for an hour. Bragnan still asks before it
  pays, uses a secret of your vault, deletes for good or acts on your computer. ([Approvals](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md))
- **Fixed:** after a text made to steer the assistant, an address that you did not give is asked about even if you had allowed any address.
- **Fewer doubts for nothing.** The second look read your last message alone. "Try again" now goes on with what you said before.

### Languages
- **Fixed:** times such as "6 hours ago" were joined to words made for a date ("used on 6 hours ago"). This is put right in ten languages, on
  the screens of APIs, banks, email, calendars, contacts and others. The permission of a bank now gives the day it ends.
- **Fixed:** dates, delays, lists and names of countries stayed in English in Armenian, Azerbaijani and Georgian, in browsers that do not know these
  languages: "-2 h" instead of the words. Bragnan now brings its own.
- **Fixed:** in the public demo, the cards of requests had an English title in every language.
- **Fixed:** titles made by Bragnan started with a capital in Georgian, which has none there.

### Server
- **Fixed:** in **Administration → Server activity**, the chart of the disk over thirty days had no readable date.

### Answers
- **A proposed answer asks for what it needs.** When you press "I give you my email", a field opens under it, and your message leaves with the address in
  it. Before, only the words of the button were sent. On the web, on the phone and in the terminal.
  ([Questions with answers to press](https://github.com/ndnci/bragnan/blob/main/docs/guide/answers.md#viewchoices))
- **Fixed:** an empty **Answer** card could show while Bragnan was still working. Some models send a line break before they act or think, and it was
  taken for the beginning of the answer. The card now comes with the first word.

### Web search
- **Fixed:** the search engine installed with Bragnan (SearXNG) could find nothing at all, because the few general engines it asked refuse the addresses
  of many servers. It now asks Yahoo, Bing and Mwmbl too. Nothing to do: it comes with the update.
  ([Web search](https://github.com/ndnci/bragnan/blob/main/docs/operations/web-search.md))

### Long conversations
- **Bragnan no longer forgets the start of a long conversation.** It used to send only the last messages to the model. The older ones now become notes, and
  the last ones stay word for word. You wait for nothing, and every message stays on your screen.
  ([Long conversations](https://github.com/ndnci/bragnan/blob/main/docs/guide/models.md#long-conversations))
- **You choose from how many tokens**, or turn it off, in **Administration → Shared models**. This also counts for the work of a long request, and a model that
  takes little gets notes sooner instead of failing.

### Models
- **You choose how much the models of Vercel AI Gateway think.** **Quick** and **Deep** now work with them as they do with OpenRouter. The small calls of
  Bragnan, such as finding a title, no longer wait for a model to think when it can answer without.
  ([How much it thinks](https://github.com/ndnci/bragnan/blob/main/docs/guide/models.md#how-much-it-thinks))

### Bragnan knows itself better
- **Fixed:** Bragnan could tell you that a setting does not exist when it does. Blocked by a website, it said that nothing gives it another
  address: **My Bragnan → Ways out** does. It now finds a setting by the problem you describe, by its meaning where the search of the memory by
  meaning is on, and it no longer says that something does not exist because one search missed it.
- When a website refuses it without saying why, Bragnan now tells you that a way out exists, for the case where your server's address is what is
  blocked.

### What you ask again and again can come by itself
- When you ask for nearly the same thing on three different days (the weather, a rate, a summary), Bragnan proposes under its answer to do it by itself.
  One button, then you choose the day and the hour, and approve before it starts. It proposes this once for the same thing, and not when one of your
  automations does it already. The switch is the one of advice: **My Bragnan → Assistant → Advice**.
  ([Advice](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md#advice))

### Ways out for everything
- **You choose what goes through a way out**: besides pages, the browser, APIs and programs, there are now searches, email, calendars and
  contacts, and AI models. One choice for all of them, or one for each: always, for some sites, or only when a site refuses your server. Email,
  calendars and models stay off until you choose them. ([Ways out](https://github.com/ndnci/bragnan/blob/main/docs/guide/ways-out.md))
- **Searches take your way out when search engines refuse your server.** The ways out that already read pages do it from this version on;
  untick **Searches** to stop it.
- **If your home or your VPN stops working, Bragnan can go on without it.** It is a choice of each way out. At first, it still stops and says why.

## 0.23.0 — 2026-12-28

### Bragnan tells you what would help
- **You no longer need to know every mode, nor when to choose it.** Under an answer to a hard question, or when you doubt it, Bragnan proposes to think
  longer, to ask other models or to start a deep research. When you write that it is urgent while your other requests work, it offers to let this one go
  first. One button, and nothing happens until you press it. On the web, on the phone and in the terminal.
  ([Advice](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md#advice))
- **It does not insist**: most answers have none, and after five you left alone it stops for a month. Turn it off in **My Bragnan → Assistant**, or for
  everyone in **Administration → Features**.

### Your server
- **Fixed:** the window that changes the main domain could stay on "Preparing…" when the change was done.

## 0.22.0 — 2026-12-27

### Helpers that work together
- **The helpers of a big request tell each other what they find.** Each one knows what the others are doing and leaves it to them. When one finds
  something that changes the work of another, or a page already read, the others know it before their next step, and you see it in the steps of
  each. On at first, with a switch of its own in **My Bragnan → Assistant**. In our trials it made requests neither faster nor cheaper.

### Your files
- **New files put themselves away**: what Bragnan makes goes to one folder, what you send it in conversations to another. Your rules and your habits still
  come first, a button puts the earlier files away, and it can be turned off. ([Your files](https://github.com/ndnci/bragnan/blob/main/docs/guide/files.md))
- **Before you delete a file for good, Bragnan says where it is used**: conversations, tables, robots, with a link to each. A conversation then
  keeps the file's name and a badge with the day it was deleted, instead of an empty place.
- **Files sent together are numbered**, from two on: a small number on each one, while you write and once it is sent. Write “file 2” and Bragnan
  knows which one you mean, on the web, on the phone and in the terminal.
- **Fixed:** on the phone, **Your computers** showed the name of a text instead of the text for coding agents, the mouse and the keyboard.

### Updates
- **Several versions behind? Go straight to the newest.** **Administration → Updates** now says that it includes all the others. You can still install
  any version in between. ([Updates](https://github.com/ndnci/bragnan/blob/main/docs/operations/updates.md#from-which-version-to-which))
- **An update that goes past a version whose changes need your attention says so**, and names it. Updates that install themselves stop before
  such a version, instead of going past it.
- Every version is now tested by updating a real older one, five versions behind, in one go; and by an update that fails, after which the older version
  must run again with everything in it.
- **Fixed:** when a new version did not start, going back to the one before could stop halfway, or leave it unable to start: the new version was
  still changing the database that had just been put back, or had a service that the older one does not know. Your backup was never touched.

### Your time zone
- **The time zone comes from your device.** An account made by the installer had the one of the server, often UTC: the first device that opens Bragnan
  now gives its own. ([Your time zone](https://github.com/ndnci/bragnan/blob/main/docs/guide/profile-and-spaces.md))
- **When your clock and your account do not agree, the home screen asks once** which one to follow, and does not ask again if you keep yours. A button
  in **My Bragnan → Profile** takes the time zone of the device.
- **What is already planned can follow**, on the web, on the phone, in the terminal or by asking Bragnan: each automation and reminder keeps its hour on
  the clock.

### On your computer
- **Fixed:** a flaw in a part of the desktop app for Linux (RUSTSEC-2026-0724, published on 2026-12-27): another program of your session could cut the app off from
  the desktop, and its notifications with it.

## 0.21.0 — 2026-12-27

### Notes and files together
- **Notes name each other** between double brackets, and each one shows which others name it. **Comments** stay beside a file, on the whole or on some of its
  words. ([Notes and comments](https://github.com/ndnci/bragnan/blob/main/docs/guide/notes.md))
- **Several people write in the same file of a shared space at the same time**, each seeing where the others are.

### Your bank and your health
- **Bank accounts**: ask what you spent, what arrived or what is left. Bragnan reads your accounts through Enable Banking (Europe) or SimpleFIN (US and
  Canada), with a key of yours, or a statement file. It cannot pay or move money. ([Bank accounts](https://github.com/ndnci/bragnan/blob/main/docs/guide/bank.md))
- **Health data**: your phone tells how you slept, walked and trained, one line a day. Only models on your own network read it, unless you allow online ones.
  ([Health data](https://github.com/ndnci/bragnan/blob/main/docs/guide/health-data.md))

### Video calls
- **Have the notes of a call made for you**: give the link of a Google Meet, Zoom, Microsoft Teams or Jitsi Meet call. A guest that says it is an AI comes in,
  listens and makes the notes. You approve each call, and no sound is kept. Experimental and off at first. ([Notes of video calls](https://github.com/ndnci/bragnan/blob/main/docs/guide/calls.md))

### Recordings
- **The notes say which voice speaks**, "Voice 1", "Voice 2", in a recording and in a call Bragnan joined. An administrator adds the model for it in
  **Administration → Voice models**; it runs on your server, whoever writes the words down. Tell Bragnan who is who, and the names are in your notes.
  ([Notes of a recording](https://github.com/ndnci/bragnan/blob/main/docs/guide/recordings.md))

### In your groups and on your phone
- **A group of a chat app can be about a shared space**: its members ask the assistant there about the files and the tasks of that space, and nothing else. Off
  at first. ([Chat apps](https://github.com/ndnci/bragnan/blob/main/docs/guide/chat-apps.md))
- **Widgets** ask Bragnan something from the home screen and show what waits. Those of the iPhone, and the Apple Watch app, are experimental.

### Screens
- **The search finds your files in every space you can open**, by their words in any order, and one you just sent at once. Until now it looked in
  your own space only.
- Sizes of files are written as your language writes them.
- When something failed, the message beside the sphere no longer goes under the bar at the top.
- On the phone, once you delete the last request of a conversation, the one before it comes back at the top.
- The account menu is read correctly by screen readers, and what deletes or signs out is easier to read in every menu of the light theme.
- A request that nobody wrote any words for, files sent alone for example, no longer shows an empty message.
- **When the search engines do not answer, Bragnan says so** and goes on without them. Until now it tried other words again and again, for nothing.

### Fixes
- **An automation that the assistant always refused to change**, saying that it held a secret: about one in 600 had an identifier that looks like the number
  of a payment card.

## 0.20.0 — 2026-12-27

### Packs
- **Skills, automations, connections and instructions for one purpose, added at once** in **Skills → Packs**: everyday life, self-employed work, looking
  for a job, studies, content creation, software development. You see all that a pack holds first, take only what you want, and take it away
  again. Make one from what you have and give the file to others. ([Packs](https://github.com/ndnci/bragnan/blob/main/docs/guide/packs.md))

### Agents that work with yours
- **Give work on a project to the coding agent of your computer**, such as Claude Code or Codex, in a folder you allow and with your own account. The
  other way round, Bragnan can be one of the agents of your code editor. Off at first. ([Coding agents](https://github.com/ndnci/bragnan/blob/main/docs/guide/coding-agents.md))
- **Agents outside Bragnan**, those of a service or a company that speak A2A: your assistant asks them something, with your yes. Off at first.
  ([Agents outside Bragnan](https://github.com/ndnci/bragnan/blob/main/docs/operations/mcp.md#agents-outside-bragnan-a2a))

### Your own rules
- **Checks of your own**: short programs that run before or after an action and can have your assistant ask, refuse, or hide part of what it read. They
  never allow more. Start from a ready one. Off at first. ([Your own checks](https://github.com/ndnci/bragnan/blob/main/docs/guide/checks.md))

### Show it once
- **Bragnan learns a skill by watching you work**: share a window, do the work, say what you do, and choose the pictures you give. Experimental, and off at
  first. ([Showing how you do it](https://github.com/ndnci/bragnan/blob/main/docs/guide/demonstrations.md))

### What waits for you
- **What waits for your decision is said again until you answer**: an approval, a request at its limit, a change Bragnan proposes. After 1 hour,
  4 hours, 1 day and 3 days, then no more, all of it in one message, on the devices and in the chats you chose, never during your quiet hours.
  Choose when and how many times in **My Bragnan → Notifications**, or turn it off; one thing can be left out from the inbox.
  ([What waits for you](https://github.com/ndnci/bragnan/blob/main/docs/guide/inbox-subjects.md#what-waits-for-you-is-said-again))

## 0.19.0 — 2026-12-27

### Work that does not wait for you
- **When the same limit keeps stopping your requests, Bragnan says so and proposes better values**, made from what those requests used: in your
  inbox, and under the request that waits. Accept them, choose others, or keep the limit. If you do not manage the instance, one press sends
  them to an administrator.
- **A request can go on by itself at a limit**, up to 10 times, instead of waiting for you: **My Bragnan → Assistant → When a request reaches
  a limit**. Off until you choose it, since it can cost more. Budgets, and the time you gave, still stop it. Your automations
  follow it too. An administrator can lower that number, or turn it off.
  ([Fewer stops](https://github.com/ndnci/bragnan/blob/main/docs/guide/deep-research.md#fewer-stops))

### For whoever runs an instance
All of these are off until you set them up.

- **Traces for a tracking tool**: how long each request took, its tools, its tokens and its cost, in Langfuse or any tool that takes OpenTelemetry. Never
  a word of anyone, and nothing of private conversations. ([Traces](https://github.com/ndnci/bragnan/blob/main/docs/operations/traces.md))
- **Sign in with SAML or LDAP**, beside OpenID Connect. ([Single sign-on](https://github.com/ndnci/bragnan/blob/main/docs/operations/single-sign-on.md))
- **A company directory** makes the accounts, gives roles by group, and closes the account of who leaves, without deleting anything (SCIM).
  ([Company directory](https://github.com/ndnci/bragnan/blob/main/docs/operations/company-directory.md))
- **Programs and browsers on other machines of yours**, to spare the server: add one with a code in
  **Administration → Instance → Other machines**.
  ([The sandbox on other machines](https://github.com/ndnci/bragnan/blob/main/docs/operations/sandbox-machines.md))
- **A server at home, reached from anywhere without opening a port**, by Tailscale or a Cloudflare tunnel, which the installer sets up.
  ([A way in](https://github.com/ndnci/bragnan/blob/main/docs/operations/way-in.md))

## 0.18.0 — 2026-12-27

### Talk in real time
- **Speak with Bragnan as on the telephone**, with a model of OpenAI or Google Gemini that answers at once and stops when you speak. What you ask
  for becomes an ordinary request, with the same permissions, and what needs your yes is still asked on the screen. Nothing said is kept.
- **Show it your camera or your screen while you talk**: a picture leaves only when what you show changes.
- Both are experimental, and off until an administrator turns them on in **Administration → Features**.
  ([Talk in real time](https://github.com/ndnci/bragnan/blob/main/docs/guide/talk.md))

### Phone calls
- **Have a number called for you**, to book a table or ask for a price, through your own Twilio account. You approve each call, the voice says
  first that it is an AI, and you read what was said. Experimental and off at first. ([Phone calls](https://github.com/ndnci/bragnan/blob/main/docs/guide/phone-calls.md))

### On your computer
- **Dictate in any program**: with the desktop app, press the keys you chose, speak, and the words are typed where your cursor is. Off until you
  choose the keys. ([On a computer](https://github.com/ndnci/bragnan/blob/main/docs/guide/desktop.md))

## 0.17.0 — 2026-12-27

### Your requests
- **A request that reached its limit says so, and stays that way.** After a cut of the network, or when you came back to the app in your browser, it
  could say "I am writing the answer" again although it waited for you, without the buttons to go on. **Give it more** is there again, and on a
  phone the line beside the sphere leads to it.
- **The sphere catches your eye when something waits for you**: its colour and the light around it beat, for an approval as for a limit. It
  stays still if your device asks for less movement.

### Live
- **Your inbox, your tables, your automations, your computers and the members of a space follow what changes at once**, on the web and on the
  phone. They were read again every 5 to 30 seconds before, and the count of the inbox on the phone only when you came back to it. An open
  page asks the server for much less while nothing changes, and no connection is added.

### Change a message
- **Edit a message you sent**, from the menu beside it. It goes back where you write, with its files and what you had asked for: change the
  words, add or remove a file, turn deep research on, pick another model. Bragnan answers from there; the first version stays, and arrows
  under the message go from one to the other. In the phone app too, and in the terminal with `/edit` and `/back`.
  ([Change a message](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md#change-a-message))

### Compare models
- **Ask the same thing to several models** and read their answers side by side, with what each one cost and how long it took: from the menu of
  your message, **Compare models**. Go on with the one you prefer. These answers read and search, and do nothing else.
  ([Comparing models](https://github.com/ndnci/bragnan/blob/main/docs/guide/models.md#comparing-models))

### An interpreter
- **Talk with somebody whose language you do not speak**: each of you presses the microphone of your side and speaks, and Bragnan writes it and
  says it in the language of the other. 183 languages to write, those your voices speak to listen to. It is private: Bragnan knows
  nothing of you there and remembers nothing of it. From the **+** menu of your message, in the phone app under **More**, and in the
  terminal with `bragnan interpret`. ([Interpreter](https://github.com/ndnci/bragnan/blob/main/docs/guide/interpreter.md))

### An app on the web
- **Give an app you made an address that anyone can open**, without an account, with a password if you want one. Visitors see a copy of
  its page, with its sliders, tables and charts; nothing they press sends anything, and what the page reads from your own services stays out
  of it unless you choose otherwise. Off until an administrator turns it on in **Administration → Features**.
  ([Apps](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md#apps-skills-apis-and-mcp))

### Services you connected
- **Allow an action of a connected service for longer.** The arrow of **Allow** now works for the services you add (MCP): this action, or
  **everything with** that service, until the request ends, for an hour, or always. Before, a service that said nothing of its actions was asked
  about at every single one, and "always" was not kept. What you allowed is in **My Bragnan → Permissions**, to take back.
  ([Approvals](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md))
- **The screens of a service no longer fill the answer.** Only the last one is shown, folded to one line on a phone; those before it are behind
  **Earlier screens**.

## 0.16.0 — 2026-12-26

### Your documents, always up to date
- **Choose a folder of your drive, and Bragnan keeps its documents in its memory.** Google Drive, OneDrive, Dropbox, Nextcloud, WebDAV or S3: ask
  about a contract without saying where it is. What changes is read again, what you delete is forgotten a day later, and your files are never
  touched. In **Memory → Documents**. An administrator turns it off in **Administration → Features**.
  ([Folders kept in the memory](https://github.com/ndnci/bragnan/blob/main/docs/operations/drives.md#folders-kept-in-the-memory))

### A memory that stays tidy
- **Once a week, Bragnan looks over what it remembers of you.** Memories that say the same are proposed as one, two that contradict each other are
  put to you, and what is over is proposed to be forgotten. You answer at the top of **Memory**, and can take apart what was put together for 30
  days. In **My Bragnan → Assistant**, let it put together by itself what says the same, or turn it off. Nothing is ever forgotten without you.
  ([Tidying the memory](https://github.com/ndnci/bragnan/blob/main/docs/guide/memory-tidying.md))

### Your address book
- **Bragnan finds the address or the number of the people you name.** Connect your contacts in **My Bragnan → Contacts**: Google, Outlook,
  iCloud, Fastmail, Nextcloud or another CardDAV server, or the file that your phone exports. "Write to Zoé that I will be late" is then
  enough. It only reads, for you alone, and an email still waits for your approval. In the terminal: `bragnan contacts <name>`. An
  administrator turns it off in **Administration → Features**. ([Contacts](https://github.com/ndnci/bragnan/blob/main/docs/guide/contacts.md))

### Goals it keeps at
- **Give Bragnan a goal, and it goes on by itself until it is reached.** "Keep going until the table has ten bikes": it works turn after turn
  in the conversation, and a short check after each one says whether the goal is reached. You are told when it is, or when you are needed.
  It has 10 turns unless you say otherwise, stays within your budget, and still asks for your agreement when it should. See and hold your
  goals in **Tasks → Goals**, under their answers, or with `bragnan goals` in the terminal. An administrator turns it off in **Administration →
  Features**. ([Goals](https://github.com/ndnci/bragnan/blob/main/docs/guide/goals.md))

### Automations that improve
- **Tell me only when something is new.** An automation can compare with what it told you last time and leave you alone when nothing
  changed. Turn it on under its request, or say "only tell me when it changes".
- **When I write certain words.** "When I speak of the visa, remind me of the photos": an automation can wait for words you write to
  Bragnan. Nothing is spent until you write one.
- **Bragnan proposes better automations, and repairs those that fail.** After a few runs it may propose to run less often or to ask more clearly;
  when a program keeps failing, it writes a corrected version that reaches the same sites. Nothing changes before you accept, in
  **Automations** or with `bragnan automations` in the terminal. Turn it off in **My Bragnan → Assistant**, or for everyone in
  **Administration → Features**. ([Automations](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#automations-that-improve))

### Actions that are watched
- **A second opinion.** Where Bragnan acts without asking you, each weighty action is first compared with what you asked. When it does not
  fit, Bragnan asks you and says why. Choose where in **My Bragnan → Permissions**: where it acts freely, for every weighty action, or never.
- **Hidden orders.** Some pages and emails hold orders for an assistant in characters that nobody sees. Bragnan takes them out, tells
  you, and from then on asks before anything leaves that request.
- **Keys and card numbers never leave without you.** An action that would send a private key, the key of a service or a card number
  always asks, whatever you allowed before.
- **Texts read twice** (off by default): the model looks for orders to an assistant in each text from outside. An administrator turns it on in
  **Administration → Features**. ([Watched actions](https://github.com/ndnci/bragnan/blob/main/docs/security/watched-actions.md))

### Your data and your model
- **Hide your personal data from the service of your model.** Email addresses, phone numbers, bank accounts, payment cards, your name and the
  words you list are replaced before a conversation leaves, and put back in the answer and in what Bragnan does for you. Turn it on for every
  service in **My Bragnan → Models**, or for one service on its card. Off by default.
  ([Hiding personal data](https://github.com/ndnci/bragnan/blob/main/docs/security/personal-data.md))

### A security check
- **Health looks at how your server is set up**: administrators without a second step at sign-in, an assistant that acts without asking for others,
  sensitive features that are on, accounts nobody uses, sign-ups open to anybody, backups anyone could read. Each has a button to the screen
  that repairs it, or **Leave it as it is** when it is your choice.
- **Your forgotten devices and tokens** are counted there, and one button closes them all.
- Once a week, administrators are told when something new needs care. `bragnan doctor` says the same on the server.
  ([Health](https://github.com/ndnci/bragnan/blob/main/docs/operations/health.md#security))

### Screens
- **Every message box has a mark**: a triangle for what needs care or went wrong, a tick for what went well, an "i" for the rest. Until now, about 150 of
  them had only their colour, which says nothing to people who do not tell colours apart.

## 0.15.0 — 2026-12-26

### On your phone
- **Share with Bragnan from any app**: a link, a text, pictures or files wait in the message, where you say what you want done with them.
- **Your assistant can ask your phone for what only it has**: where you are, a contact that you pick, what its calendars hold, or an event to
  add. The app says why, shows what would be sent, and sends it only when you press the button. Your place is rounded to about a
  kilometer unless the exact one is needed, and nothing is read in the background. An administrator turns it off in **Administration →
  Features**. ([The phone app](https://github.com/ndnci/bragnan/blob/main/docs/operations/mobile.md#what-your-assistant-can-ask-your-phone))

### In your own browser
- **Bragnan can read and use pages in your browser, where you are signed in**, on the sites you allow one by one in its extension: follow
  an order, answer a message, fill in a form. Acting asks you first, once for each request; passwords, codes and bank cards are never read
  nor filled. A frame says when it works in a page, with a button to stop it. Off until an administrator turns it on in **Administration →
  Features**. ([Your own browser](https://github.com/ndnci/bragnan/blob/main/docs/guide/browser.md))

### Recordings
- **Notes of a meeting, from its recording.** Attach a sound or a video to a message, or name one that is in Files, and ask for its notes:
  Bragnan writes down what is said, with the time of each passage, up to 4 hours, then sums it up, lists what was decided or makes your tasks. The sound goes to
  what you use for your voice, this server or a provider. A long recording goes on where it stopped. An administrator turns it off in
  **Administration → Features**.

### Automations
- **Ask for a change, in one click.** Each automation has a button for it, in the list, on its page and with its messages in the inbox: choose
  what is asked most often (shorter messages, less often, better) or write it in your own words. Bragnan already knows which one it is, its
  settings and its last runs. In a terminal: `bragnan automations ask`.
- **A run that failed can be repaired from the history**: Bragnan finds out why, and proposes a correction.
- Your assistant can now read an automation and change its request, its time or its pause. You see what it was and what it becomes before
  you approve. An automation that is not complete is no longer put to you: the assistant corrects it first.
- **Approve the next versions too.** The arrow beside Approve has "Always, for this automation": the next versions of its program are tested
  and then run without asking you, as long as they reach no other site and may do nothing more. Otherwise you are asked, and told why. You take it back
  on the page of the automation. In a terminal: `bragnan automations approve --always`.
- On a phone, the name of a step is no longer cut in the middle of a word.

### Connected services
- **An automation can start from what happens in a connected service (MCP)**: a new incident, a new order, a table that is booked.
  Choose the service and what happens there in Automations, or ask in the chat. Bragnan asks the service what is new, so it
  works on a server at home too; one that no longer answers is shown, and you are told when the automation is paused for it.
- **A connected service (MCP) can ask you something in the middle of an action**: a date, a choice, or a page to open. The question
  shows who asks, in the place where Bragnan asks for your approval, on the web, in the phone app and in the terminal. Your answer goes to that service
  only, the assistant does not see the question, and not answering stops the action.
- **A connected service can show its result in a screen of its own**: a map, a plan, a board, under the answer, and in the whole window if you
  like. That page is kept apart: it gets this result and nothing of your conversation. What it wants to change asks you first, and what
  it writes waits in the message box until you send it.
- Bragnan speaks the newest revision of MCP (2026-07-28) and still the older ones, with the services you connect and with the apps that use
  Bragnan. There is nothing to change.
- When you come back from signing in to a service that names itself, Bragnan checks that it is the one you were sent to.

### The assistant's browser
- **A light browser for its helpers.** For a big request, the assistant hands parts of the work to helpers that read side by side.
  Each now opens pages with Lightpanda, which takes about 300 MB of memory instead of 1 GB. Choose another one, or the same as the
  assistant, in **Administration → Instance → Code sandbox**; the installer and the first visit ask too. A page it cannot use goes back
  to the assistant's own browser. It takes 0.35 GB of disk, downloaded only where the browser is on.
- A request that finds every browser taken waits for one, instead of failing at once.
- The browser you choose, and the limits of the sandbox, are shown and tried as soon as they are saved, not after a restart.
- The browsers of the list have their logos and say which program they are.
- **Deep research** says how many helpers at once suit your server, and accepts up to 50.

## 0.14.0 — 2026-12-26

### Tables
- **Tables of your own**, with the columns you choose: job applications, prospects, stock to watch, expenses. Start from a model, from
  nothing, or ask Bragnan to make it. Filters, groups, totals, views you keep, computed columns, links to people, files, tasks and rows of
  other tables, and who changed what.
- **Your assistant and your automations fill them, and count in them.** A column can hold a value once only: what an automation finds every
  morning is never added twice. Deleting rows always asks you first.
- **Look at a table as cards in columns, a calendar or a chart**, and keep it on your home screen with its number.
- **Import a file**: CSV, Excel, or what Notion, Airtable and Google Sheets export. What each column holds is guessed, you correct it before
  anything is made, and the lines that could not be kept are shown.
- **A table can start an automation**: when a row is added, or when a column takes a value. The task it makes can say what the row
  says: `Answer {Company}`.
- In the terminal: `bragnan tables`, to see them, add and change rows, import a file and take one out.
- In the phone app, under **More**: find rows by words or by their state, add one, change it.

### Tasks
- **Leave a task to Bragnan and it does it by itself**, as soon as possible or on the day it is due, one at a time, once the tasks it
  waits for are done. You are told when you can read the result, and you mark it done yourself. What needs your agreement still asks you,
  and your budget applies. Tasks you had marked before do not start by surprise. Turn it off in **My Bragnan → Assistant**. In the
  terminal: `bragnan tasks leave`. ([Tasks left to Bragnan](https://github.com/ndnci/bragnan/blob/main/docs/guide/tasks.md))

### Moving in
- **Bragnan can move you in by itself from the server of your old assistant.** In **My Bragnan → Import → From a server (SSH)**, choose **Ask
  Bragnan to take care of it**: it finds the assistant, brings what it has, checks that nothing is missing, says what is left to do, and offers to
  pause the old one. It asks before it changes anything there, unless you let it do the simple things alone. An administrator can turn it off.
- An assistant that Bragnan does not know is no longer refused: its documents and its files are imported.

### Every morning
- **A morning brief**, at the time and on the days you choose: what matters today, from your calendar, your tasks, your reminders, your email
  and what you have not read in Bragnan, and one thing more in your own words, such as the weather. Turn it on in **My Bragnan → Morning
  brief**, at the first visit, or by asking for it. It only reads, and nothing is sent before you turn it on. In the terminal: `bragnan brief`.

### Chat apps
- **Matrix: a room that somebody else joined is no longer read as a private one**, but as a group, once you connect it. After a third person joined a room linked to your Bragnan, what they wrote
  there could be taken for yours. Bragnan now asks who is in the room each time a message arrives.
- **Your assistant has a menu of commands in Telegram, Discord, Messenger and WhatsApp**, each with its emoji (WhatsApp takes none), in your
  language: today's tasks with a button to tick them, your calendar, your unread messages, what is going on, the model, what you
  spent… They answer at once and cost nothing. In the other apps, `help` writes the list.
- **`/stop` now stops the answer being prepared. `/unlink` unlinks the chat**, which `/stop` did until now.
- `/new` starts a new conversation without leaving the chat.
- **Your assistant answers you in groups, and each topic is a conversation of its own**: one for work, one for the house, one for a trip,
  with the same memory. On Telegram, Discord, Slack, Mattermost, Rocket.Chat, Zulip and Matrix: add it to a group and write `/here`
  (`!here` on the last five). It answers only you there. My Bragnan → Chats and `bragnan chats` show your groups and topics, what is answered, and
  which topic of your memory each one is about.
- **Send voice messages, pictures and files from your chat app**: a voice message is written down and answered, pictures and documents
  are read and kept in Files → From chats, and several pictures sent together are one request. In every app but Teams, Nextcloud Talk,
  IRC and XMPP. On Slack and Feishu, your administrator adds one permission first
  ([how](https://github.com/ndnci/bragnan/blob/main/docs/operations/chat-apps.md)).
- A long voice recording from an iPhone is no longer heard as silence by the voice service of the instance.

### Your requests
- **A past request opens at once, with its answer.** It no longer goes through its steps again as if it were being done, and going back to
  one you have just read is immediate.
- **A long message is read in full**: press the message, or **See the whole message** in its “…” menu, also in the phone app.
- **The map of a request can be read.** It goes from left to right, or from top to bottom on a phone, each step has its icon, its tool and
  its state, and it opens on the first steps instead of shrinking all of them.
- On a phone, the “…” menu of a message is under it, and the message has the whole width.
- Sentences dictated with Safari are no longer stuck together (“two adultsAnd for lunch”).
- In an answer, the name of a fact is no longer cut into pieces of a few letters on a narrow screen.
- **Choose how much Bragnan thinks.** In the “+” of the message box, beside Deep research: **Quick** answers at once, **Deep** thinks longer
  on a hard question, and costs more. Without a choice nothing changes: the model thinks as it usually does. What the model in
  use does not allow is greyed out, with the reason. It works with OpenRouter, Anthropic, Gemini, OpenAI
  and a ChatGPT plan. In the terminal: `--think quick`, `--think deep`. An administrator can turn the choice off in Administration → Features.
- **The newest models of OpenAI work with a key.** GPT-6 Astra, GPT-6.1 Sol and GPT-6.1 Terra call tools only through another address of OpenAI,
  which Bragnan now uses. If you have an OpenAI key, you have nothing to do.
- **Urgent requests.** Mark a request as **Urgent** in the “+” of the message box, or in the “…” menu of a message already sent: your other
  requests stop where they are, say which one goes first, and go on by themselves after it. In My Bragnan → Assistant you choose whether
  all of them stop, only as many as needed, or none. In the terminal: `--urgent`, `/urgent`, `bragnan requests urgent`.
- **Requests that work together.** One of your requests can look at what the others are doing, tell one what it needs, wait for the result of
  another, or hand a piece of work over to a new request with its own card. You see it all in their steps. What comes from another
  request never allows anything you did not allow, and private requests stay apart. You can turn it off in My Bragnan → Assistant, and an
  administrator in Administration → Features.
- In the details of a request, the buttons that open a training, what it learnt or a robot have their words again.
- Phone app: a message deleted from its full-screen answer is no longer shown in the conversation when you go back.

### Videos and sounds in an answer
- **A link to YouTube, Vimeo, Dailymotion, SoundCloud or Spotify plays inside the answer**, on the web and on the phone, once you press
  **Play here**. The site is asked for nothing before that. PeerTube works too, on the servers an administrator names. It can be turned
  off for everyone in **Administration → Features**.

### Sharing an answer
- **A link that shows an answer, or the whole conversation, to someone without an account**, with its charts and tables. **Share by link…** is
  beside the copy button. It shows a copy made at that moment, for 1 to 90 days or until you stop it, without your files nor what your
  connected services show. In the terminal: `bragnan requests share`.

### Scans and photos
- **Bragnan reads scans and photos of text.** A scanned contract, a photographed receipt or letter: a model that reads pictures, one you
  already have, writes down what each page says. Attach it, or add it to **Memory → Documents** to search and quote it. Only the pages without
  text are read this way, and your spending limits count.
- **On your own server if you prefer**: a small model made for reading, among the local models, is used first.
- **Scan paper with your phone.** Behind the paperclip of the phone app, **Scan a document** photographs page after page and makes one PDF.
- **A document that could not be read says why**, and is read again with one press.

### Word, Excel and PowerPoint
- **Ask Bragnan for a presentation, a budget or a letter, and get the file**: a Word document with its headings, tables and table of
  contents, an Excel workbook with formulas, totals and charts, or a PowerPoint presentation with charts you can change and notes
  for the one who speaks. Five looks to choose from. It works on every server, without the sandbox.
- **They are shown** under the answer and in Files, without downloading them, and so are those you upload.
- It never writes over a file of yours, and refuses formulas that would reach a website or another file.

### Other apps (MCP)
- **Your assistant can add an MCP server.** Ask it for a service: a card under its answer shows the address and why, and **Connect** takes you
  to the sign-in, or asks for the token. It can also check a server, rename it, turn it off, and remove it after asking you.
- **A sign-in for servers that also work without an account**, such as Product Hunt's. They were shown as working while most of their tools
  were refused. **Sign in** is now beside them; for a server you already have, press **Check** once.
- Sign-ins also work with services that read a client's own document instead of registering it (CIMD).

### Your computers
- **My computers** also shows a computer where the app is connected and your assistant may not work yet, and says how to turn it on
  there. It used to say that no computer was connected.
- **The app for computers asks it by itself once connected**: may your assistant also work on this computer? **This computer** is also
  in the menu of the icon by the clock, and the page of your browser says what is left to do.
- **Uninstall Bragnan…**, at the bottom of **Connections and options**, takes the app off your computer with all it kept there. In a
  terminal, `bragnan-desktop uninstall` opens the same question, and `bragnan-desktop --help` says what else it understands.
- On Linux, the packages say who makes the app, its page and what it does, and software centers show its name, its icon and pictures of it once
  it is installed. Ubuntu still says “Potentially unsafe” of any `.deb` that is not from its store: the guide explains it.

### Models that end
- **Bragnan sees by itself that a model is about to stop.** It reads the list of each of your services again every day. The lists where
  you choose a model say “Its service stops it on…”, and Bragnan no longer picks such a model by itself.
- **If you chose a model that ends, you are told in time**, with the one its service recommends when it names one, and the notification
  opens the screen where you change it. You are also told when a service takes a model out of its list without a word.

### Features, in one list
- **Administration → Features** shows everything that can be on or off for everyone, with what it does, a search, and a switch. What
  needs more than a switch has the way to its screen, and what cannot be changed says why. In the terminal: `bragnan features`,
  `bragnan features on browser`.
- **The installer asks what you want on from the start**: keep the choices of Bragnan, or tick a list with the arrows and the space bar
  (`--features browser,workshop`, `--no-features wake_phrase`).
- **Your assistant in other programs.** An editor, a chat app or a script made for OpenAI can talk to your Bragnan instead, with an
  API token: it answers with what it knows of you and what it can do. It is off until an administrator turns it on
  ([Bragnan in other programs](https://github.com/ndnci/bragnan/blob/main/docs/operations/openai-address.md)).

### Updates
- **Administration → Updates → All versions** lists every version of Bragnan, with the day it was installed here, and opens what each one
  changed. In the terminal: `bragnan versions`.
- **The notes of a version can be translated, or summed up**, in the window where you read them. It uses your model once; the result is
  kept in your browser.

### Asked first
- **Bragnan asks before doing what one click does not undo**, and says what will happen: forget a memory, a document or a topic with all it holds,
  revoke a key or a link, remove someone from a space, close a virtual card, disconnect a service, stop a long job, and some forty others.
  What is undone in one click still happens at once.

### On a phone
- **The settings open on their list.** My Bragnan and Administration first show their sections, with a search; press one to open it, and
  the arrow brings you back to the list. A link to a section still opens that section.
- **Two fingers zoom inside a window**, and pressing a field no longer zooms the page by itself.

### Browsing
- **A site opens again right after one that was refused.** The error page of the first could take the place of the second, and your assistant
  read that the site did not open.

### Administration
- **The home screen everyone starts with is chosen with the same pictures as your own**, instead of a list of names, also when your
  assistant proposes it.
- The eye that hides a row of the menu no longer stays there after a click.

### The server
- **An update or an installation that was hidden can be seen again.** Administration → Updates, Server and Local models say what is
  running and at which step, with **See the progress**, also after the page was reloaded. The other buttons name what they wait for
  instead of “Another job is running”, and Administration → Server keeps how the last one ended.

### Warnings and errors
- Every warning and error is now shown the same way, on a background of its own with its mark, in the web app and on the phone, instead of
  a small line of coloured text. On the phone, an error while forgetting a memory was shown in green, as if it had worked.

## 0.13.0 — 2026-12-25

### The home screen
- **Bragnan helps you choose.** In the window of the arrangements, write what you like in your own words, then **Ask Bragnan**: it shows the
  ones that suit you, and says why. In the terminal: `bragnan settings layouts --ask "like a messenger"`.

### Your requests
- Your message has one way to copy it instead of two: in its “…” menu, beside “Delete”. In the phone app, the same menu opens with that
  button or by keeping your finger on the message. The button that copies an answer does not change.

### Models that end
- **OpenAI stops its voices on January 6, 2027** (`tts-1`, `gpt-4o-mini-tts`), `gpt-image-2` on February 10 and its transcription models on
  February 26. Bragnan no longer uses them: with OpenAI, it now reads aloud with `gpt-audio-1.5`, writes down what you say with
  `gpt-transcribe` and draws with `gpt-image-2.6-flare`. If you had chosen one of the old ones, you have nothing to do.
- With Gemini, `gemini-3.5-flash-lite` writes down what you say, in the place of a model that Google stopped.
- OpenAI asks more for the new voice than for the old one; the voices of your own server and of your browser do not change.

## 0.12.1 — 2026-12-25

### Requests that fail
- **Try again takes up the same request.** It goes on with what it had already found, in its place in the conversation, and your words
  are there once. Before, each press sent your request once more, and the next answers had to read every copy. Copies left by an
  earlier version are no longer read by the model. In the terminal: `bragnan requests retry`.
- **A model that thinks until it has no room left to answer no longer ends your request.** It is asked again, once, to answer without
  thinking at length, then another of your models takes over if there is one.
- When it still writes nothing, the message says so in your language, and offers to choose another model.
- **The limits of one request are easier to find.** When a request pauses at one, a button opens the setting for those who may change it;
  the others read who can. The setting has a card of its own, **What one request may use**, in Administration → Shared models, and
  Administration → Limits & prices leads to it.

### Your requests
- **Delete a message.** The menu beside what you asked deletes it for good with its answer; what comes before and after stays. On a
  phone, keep your finger on your message to copy or delete it. You can also ask Bragnan to do it, for example “delete the copies of my
  shopping list request”: it shows you the list first. In the terminal: `bragnan requests delete`. The files and tasks it made, and what
  Bragnan remembers from it, stay.
- In the settings, the icon of a tall line is at its top, beside its title, instead of in the middle.

### Memory
- Some long texts with accents could not be read by the database, and the search in your memory missed them. PostgreSQL goes from 17.8
  to 17.12, which repairs it, and what was missed is indexed by itself after the update. If you run Bragnan with Coolify, Dokploy or Openship, take the
  image `pgvector/pgvector:0.8.7-pg17` of the new template.

### The home screen
- The phone app has the arrangements too, in **Settings → Display**, with a picture of each.
- Opening an earlier answer no longer makes the later ones leave the thread for a moment.

## 0.12.0 — 2026-12-25

### Voice
- **“Ok Bragnan”.** Say a phrase and Bragnan listens, with your hands busy or away from the screen. Choose yours in **My Bragnan →
  Voice** by saying it a few times: it is kept only once it is recognized three times in a row and nothing else wakes it. It is
  off until you turn it on, on each device, while Bragnan is open there. Your device listens by itself: nothing you say leaves it
  before the phrase. One press at the top of the screen pauses it. The app for computers listens with its
  window closed too, and comes to the front when you call it. The phone app listens while it is on the screen: turn it on in its
  **Settings**.

### Your computer
- Once your assistant has looked at your screen, it uses the mouse and the keyboard of your computer, and no longer its own browser by
  mistake. It also finds a computer by its name.
- The app for computers takes a link to pair pasted in the place of the address, and no longer shows an old error under the next question.
- On Linux without an icon by the clock, right-click Bragnan among your programs to open **Connections and options**.

### The home screen
- **Seven arrangements of the home screen, for you to choose.** **My Bragnan → Profile → Arrangement of the home screen** opens a window with
  a picture of each, taken from the version you run, which opens as large as the screen, or a drawing if you prefer, a sentence, a search and filters. Nothing changes until you choose: yours stays the one you know.
  - **Presence, as a thread**: every question of the topic and its answer under the sphere, read by scrolling.
  - **Presence, wide**: the sphere, its steps and what it is doing on the left, a large answer on the right.
  - **Classic**: your requests in a column that folds, the conversation as a thread.
  - **Workbench**, with or without lines: your requests, the conversation in short bubbles, and on the right what Bragnan is doing now
    with the whole answer under it.
  - **Reading**: one large answer and nothing else.
- **On a phone, an arrangement of its own.** The same window has a second page for the browser of a phone, which follows the wide screen
  until you choose: Presence, Messages with or without the sphere, or one answer per screen, where a finger goes from one answer to the next.
- **With or without the sphere, the live view and the steps.** Three switches in the same window, for every arrangement.
- **Long conversations stay light.** A thread reads earlier answers as you scroll up, what you are reading does not move, and you find
  your place again when you load the page again.
- **What new members start with** is in Administration → Instance → Home screen (`BRAGNAN_HOME_LAYOUT`), and the installer asks for it,
  with a drawing of each (`--layout`). You can also ask Bragnan for another arrangement.
- **In the terminal**, `bragnan settings layouts` draws them all and marks yours; `bragnan settings set layout classic` changes it.

### The assistant knows Bragnan better
- Ask it to change a limit: it finds the setting at once, tells you when what you want is already allowed, and says so when Bragnan
  has no such setting, instead of searching until its request is stopped.
- When something needs a part that is not installed, such as voice or the code sandbox, an administrator gets a card to
  accept under the answer, instead of a link to a screen.
- Ask again for something that waits at a limit in another request: it does it, instead of saying that the result will come.
- It no longer says that voice has to be installed: speaking, and answers read aloud, work with your browser or phone. The voice service
  of the server is for speech that stays on it.
- It can say what Bragnan costs, and no longer says that a page it wrote is in your Files: you save it as a PDF with its button.

### Every day
- **New conversation** has its button, with its name: above the message box on a phone and in the phone app, where it was hidden among
  the requests, and at the top of your requests on a computer.
- **Copy what you asked** with the button beside your message; in the phone app, press your message for a moment too. The button that copies
  an answer now says so.
- The bar at the top of a window is lighter in light mode.
- The menu around the sphere always opens with its motion, also when you press it as soon as the page is there.

## 0.11.0 — 2026-12-25

### The browser of the assistant
- **A real browser.** Your assistant now browses with a complete Chromium, with a window, in your language and at your time, instead
  of a reduced one that many sites refuse at once. Its download is a third smaller.
- **A site that asks whether a person is there gets one.** Bragnan recognizes these checks (Cloudflare, reCAPTCHA, hCaptcha and
  others), says so, and hands you the page. It never answers for you, does not insist, and leaves a site alone when it says that it
  is asked too much.
- **Sites remember you.** Sign in once in your assistant's browser, and you are still signed in for the next requests. What
  sites leave is encrypted, given back to that site only and never shown to the model; private requests stay out of it.
  **My Bragnan → Assistant → Sites that remember you** has the list, **Forget** and a switch.
- **Choose the browser.** Administration → Instance → Code sandbox has four: the complete one, a light one for small servers, Google
  Chrome, and one that only reads, for very small servers. Each says how much memory and disk it takes and what it lacks, the one
  that suits your server is marked, and **Try it** shows what a site sees. The installer asks too (`--browser`).
- **Or bring your own.** Give the address of a browser that runs elsewhere, such as Chrome on a computer at home, whose address sites
  welcome, or a service that rents browsers. Your assistant opens a private window there, only on the sites you allow. Bragnan says
  before you choose it that whoever runs that browser can see its pages.
- **Look less like a program, if you decide so.** Some sites refuse any browser that a program drives. An administrator can have
  the complete browser or Google Chrome leave those marks out. It is off at first, and Bragnan says before you turn it on what the
  terms of those sites put at stake. Checks that ask for a person are still handed to you.
- Pictures of a page no longer cover ordinary sentences taken for two-step keys.
- A page with a very long run of letters, such as a font written in it, no longer freezes the assistant's browser. Two-step keys in the
  middle of a sentence are now hidden from the model too.

### Windows and QR codes
- **Large windows open on the whole screen.** Administration, My Bragnan, Files, the details of an answer and the other large
  windows have a bar of their own at the top, with two dots at its right: green for the whole screen and back, red to close. A
  double click on the bar does the same as green. This browser remembers your choice. On a phone, these windows take the whole
  screen.
- **Link a chat app with your phone.** Beside **Open Telegram**, WhatsApp, Messenger and the others, a QR code opens the same
  link on your phone. Administration → Chat apps also has one for BotFather.

### On your computer
- **Bragnan works on your own computer, where you let it.** Turn it on under **This computer** in the app, or with
  `bragnan computer` on a server, then choose the folders and the programs: it lists, finds, reads, writes, moves files, puts
  them in the bin, and starts a program. For each one, you choose who asks you: the computer, Bragnan, or not each time. Nothing
  is allowed at first, and nothing in Bragnan can change what you chose. **Stop everything** is by the clock.
- **Bragnan can look at your screen when you ask for help with it**: “what does this error mean?”, “where do I click?”. Off at
  first, chosen in the app under **This computer → Screen**, on Linux and Windows. One yes holds for one request, 15 minutes at
  most. The windows of password managers are covered before the picture leaves your computer, you can open the very picture it
  got, and it is deleted when the request ends.
- **Bragnan can use the mouse and the keyboard for you**, on what your screen shows: press, fill in, write, scroll. Off at first,
  chosen under **This computer → Mouse and keyboard**, on Linux and Windows. You are always asked, once for a request. A band at
  the top of the screen says when it does; its **Stop** button, Ctrl+Alt+B or simply moving the mouse stops it. It never writes a
  password, and stays out of password managers, terminals and Bragnan itself. On Wayland, it is on trial: buttons and fields only.
- **My Bragnan → My computers**, also on the phone: which ones are connected, what each one allows, what was done there, and
  **Disconnect**.

### Hosted instances
- **Your subscription, in Bragnan.** When a service hosts your Bragnan, **Administration → Subscription** shows your plan, its
  price, the next payment, the people and the disk you use, and the credit left for the models. Move to a larger plan, add
  credit or open your invoices from there: you confirm on the pages of the service. Only the owner sees it, and an instance
  you host yourself has none. The sign-in page of a hosted instance also offers your account at that service first.

### Server
- **An update leaves less behind.** Once the new version runs, the images of the versions before leave the disk: several GB each time
  with the browser of the sandbox. What a container still uses stays, and so does what another Bragnan of the same server runs.
- **What fills the disk.** **Administration → Server activity** shows what files, trash, database, backups, models and programs
  each take, the last thirty days as a chart, and in about how many days the disk is full at this pace.

### Commands
- `bragnan demo seed` makes its fictional account again: it refused its own password.

## 0.10.0 — 2026-12-24

### On your computer
- **An app for Linux, Windows and macOS.** Your Bragnan in a window of its own, with an icon by the clock, the notifications of
  your computer and a shortcut from any program. Type the address of your Bragnan, press **Connect this computer** in your
  browser, and it is ready. Several Bragnan fit in the same app. The page has no access to your computer.
- **The app updates itself when you ask.** When your Bragnan has a later version, press **Update now**: the app takes it from the
  releases of the project, checks its signature, and starts again.
- The files for Windows and macOS are not signed by Microsoft or Apple yet: the guide says what the system shows, and what to do.
- **Devices** names what each device is, in your language.

### Notifications
- **Your inbox keeps up with you.** A notification is read by itself once you answered it, or opened what it is about, wherever
  you did it. When several administrators were asked, one answer is enough. What waits for your decision stays unread until you
  decide. Turn it off in **My Bragnan → Notifications**, or ask Bragnan to.

### Assistant
- **The right tool in your language.** Without a model for memory search (**Words only**), the assistant found its tools with
  English words alone. It now looks in your language too, in all 22, with the words you read in **Permissions**.

### Shortcuts at the top
- **Your own shortcuts.** In the menu of your avatar, an eye at the end of each row adds it to the bar at the top, between the
  search and the notifications, or removes it: a screen, a workspace, the theme, signing out. Kept with your account, on every
  device. Bragnan and the terminal can change them too.

### Backups
- **Your own backups**, under **My Bragnan → Backups**: everything you have at one moment, to go back to it without touching what the
  others have. One is made by itself before every import, and before you go back to another one.
- **The backups of the server are listed in Administration → Server**, and an administrator restores one with a click. What is there now is
  backed up first, and comes back by itself if Bragnan does not start.
- An update, a backup or a restore asked right after another one waits for its turn instead of failing, and when the server refuses
  one, the app says the real reason.
- `install.sh restore` refuses a backup made by a newer version, and `--tidy` removes what it had kept aside.

### Reading answers
- **In full screen, go from one answer to the next.** Arrows on each side of the page, the first and the last question of the topic, and
  the arrow keys of the keyboard. Your question is there too, as a message above its answer.
- **Copy an answer** in one press, with its headings, lists and tables, to paste into an email or a document. Or as a picture, charts included:
  copied, or saved where the browser does not copy pictures.
- The first and the last question of a topic are one press away outside of full screen too.
- The buttons under “Filed under your topic” show their whole text in every language.
- On the phone too: an answer on the whole screen with the way to the others under your thumb, and both ways to copy it.

### Tasks
- **A task can come back**: every day, Monday to Friday, every week, every two weeks, every month or every year. Once it is done,
  the next one is added with its subtasks, labels, links and reminders. Say it to your assistant, or choose it under **Repeats**.
- **A clearer form.** The due date and its time are one field, with a calendar and **Today**, **Tomorrow**, **Next week**; the
  progress can be typed; statuses, priorities, lists and labels have their icon or colour. **Save** and **Delete** are where you expect them.
- **New lists and labels are made from the task**: type a name in the list, and add it. Managing them is at the end of **Show**.
- **Leave it to Bragnan** says what it does, with **Ask it now** to have it done.
- Every date and time of the app is picked the same way, in your language, on every browser.
- **The week starts where it does in your language**, in every calendar: on Saturday in Arabic, on Sunday in Japanese, Korean,
  Hindi and Portuguese.

### Support
- **My Bragnan → Support**, and the settings of the phone app: the Discord to ask and talk, and GitHub to report a bug or propose an idea.
- **Sponsor Bragnan.** **My Bragnan → Support** says where to give to the project, once or every month: GitHub Sponsors, on the
  page of NDNCI, the organization that makes it. The repository has its **Sponsor** button, and Bragnan and the terminal know the address.
- **The count of installations is harder to inflate.** For those who said yes, the weekly message carries the week and a small
  proof of calculation, a few seconds once a week. **Administration → Updates** still shows everything that is sent.

### Code sandbox
- **Its limits are in the app**: how many programs and workshops at the same time, their memory, processors and disk space, in
  **Administration → Instance**. What is recommended for your server is always beside the field; left empty, a limit follows the server.
- A field says when everything open at once would take more memory than the server has, and you are told once when your server
  changes and another limit is recommended. Limits already set on the server stay, and the app says so.
- **The memory of each service of Bragnan too**, in **Administration → Server**: what it uses now, the most it may take, and a
  button to change it. That service alone starts again, and goes back to what it had when it does not run with the new limit.
  In a terminal of the server: `./install.sh memory worker 3072`.

### First conversation
- **"I don't know where to start"**, under the greeting until your first request, on the web and on the phone (`/start` in
  the terminal): Bragnan gets to know you with a few short questions, looks at the site you give it, says what it
  understood, and remembers it once you agree. Then it offers what to begin with.
- **Your own card** in **Memory → People**, first in the list and marked **You**.

### When something is full
- **Bragnan says what it waits for.** All the places to run a program taken, the server busy with other requests, your storage
  full: it is written under the request, with the time it has waited, and with buttons for what can be done: make room, change
  the limit, or see what the server is doing. In the web app, on the phone and in the terminal.
- A program waits for its place, up to half a minute, instead of failing at once.
- Whoever runs the server is told once when a limit is often reached. **Health** lists these limits, with what the server could take.

### Ways out
- **Sites that refuse your server can see another address.** Some shops and services turn away everything that comes from a server. Under
  **My Bragnan → Ways out**, let your assistant go out by your home: with Tailscale, or with the WireGuard file of your internet box or of a
  Raspberry Pi. It is free. A VPN or a proxy you already have works too.
- **You choose what goes through it** (the pages it reads, its browser, your connected APIs, its programs) **and when**: always, for some
  sites, or only when a site refuses.
- **Bragnan says when it would help.** When a site refuses the address of the server, a card under the answer offers to set one up.
- It checks which address sites really see, and nothing leaves by the server in place of a way out that fails.
- Administrators can set one for everyone, and install the **Tunnels** part that Tailscale and WireGuard need.

### On a phone
- **The answer has the screen.** As soon as there is something to read, the sphere goes to the top corner, small, with what it is doing
  beside it, and the top of the answer stays in sight while you scroll. In the browser of a phone and in the phone app.
- What you asked and what the sphere says are messages with a tail on their side, as in a messenger. When the sphere says more
  than two lines, touch its message to read all of it.
- What speech recognition does with your voice is said once, in a window, the first time you dictate, and no longer under the
  message box each time. **My Bragnan → Voice** says it too.
- What Bragnan says after an action starts a new paragraph while you watch it being written.
- **The full screen of an answer can always be left.** On a phone, its buttons went away with the first lines of a long answer, and
  the two arrows to its start and its end stopped in the middle of the text. The buttons stay at the top, below the
  clock, and the arrows have a line of their own under the text.
- **On a phone held on its side**, the message box is one line and the sphere goes to its corner: there is room for the answer.
- **Nothing goes under the clock of a phone** when Bragnan is on its home screen: the buttons, the sphere and the windows start below it.
- **While an answer is written**, the steps are shown whole or not at all, never cut in two.
- In the phone app, a PDF, a video or a sound you send is a small card with its icon, as in the browser, and no longer its name in grey.
- **Long texts have room.** In about thirty places, a question, a name or an explanation was squeezed into a narrow column beside its
  buttons: the buttons go under it when both do not fit. A very long question is folded in the window of its request, with **Show more**.
- **On Android, the keyboard no longer hides what you write**: the message box and the forms stay above it.

### Settings
- **Bragnan proposes the setting that is in its way.** When something is off, not set up or set too low for what you asked, a
  card under the answer shows the value now, the new one and why. **Accept** does it at once; a key is typed in the form, already
  filled in; what is sensitive asks for your password. Nothing changes before you accept.
- **Not an administrator? Ask one in one click.** They get the same card in their inbox, and you are told of the answer, with a
  button to go on with your request. In the web app, on the phone and in the terminal (`bragnan inbox --answer`).
- Requests for a feature that is off now reach the people who may set it up, and wait in their inbox.
- **Bragnan knows what it can do, whatever the model.** It knows what is off, not set up or not connected here, says so with the
  screen to open, and proposes it, instead of answering that it cannot. A model that cannot use tools says that another one can,
  with the link, instead of denying what Bragnan does.
- **Models without tools answer.** A small local model that refuses tools (Ollama, vLLM, llama.cpp, some models of OpenRouter) made
  every request fail; it now answers without them.
- **Health** also says whether web search, memory search and a chat app are set up, with a button to do it.
- A card that waits for your decision under an answer is shown from its top: you see what you accept, also in a small window.
- The inbox of the phone app reads what is new each time you open it.

### Answers connected to your APIs
- **A table, a chart, figures or cards can show what an API says now**, once you connected it: the answer reads it again when you
  open it, or every so often while it is on screen. A gear at the top right says how long what was read is kept and how
  often it is read again, set by your assistant to begin with.
- **Buttons and forms can send to your APIs**: a booking, a contact, an order marked as sent. You press, never your assistant; the first
  time, a window says where it goes and what leaves. Deleting is asked every time.
- Your key never leaves your server, a view can only read, and only what you filled in is sent.
- On the phone too; in the terminal and in chats, an answer shows what it read.

### Apps made from an answer
- **An answer with settings, quantities or an API can become an app of yours**: the button at the top of the answer keeps it as it is, sliders,
  tables and buttons included, in **Apps**. Ask your assistant, or use the phone app, too.
- **Configure** chooses which of your connections an app goes through, or adds one; **Ask Bragnan to configure it for me** has your
  assistant do it. Your keys stay in your vault, whoever made the app.
- Installing such an app says what it reads and what its buttons send, line by line.
- **Before an app is published, what is personal in it is shown**: an address, a phone number, your name. Have it corrected, or send it
  as it is.

### When a model does not answer
- **Errors are said in plain words**, in your language, with what you can do: the key was refused, there is no credit left, the
  provider has a problem… **See the original error** shows what the provider answered, word for word.
- On the phone too, with the same buttons: try again, or choose another model.

### Pictures
- **The pictures you send are seen**, small under what you asked, and as large as the screen with a press. A video or a sound opens in
  Files. In the browser and in the phone app.
- **Bragnan shows pictures of web pages in galleries too**, all at a glance or one after the other, with the page each one comes
  from. Large, they follow one another with arrows, the keyboard or a finger, and a counter says where you are.
- **A picture never makes a request fail any more.** When your model reads text alone, another of your models that reads pictures
  answers. Without one, Bragnan answers, says that it did not see the picture, and a button asks a model that reads them. The list of
  models says which ones do. Very large photos are made smaller by themselves.
- No site learns that you look at its picture: your instance fetches it, checks that it is one, and makes it again without what
  it could hide.
- The phone app shows the pictures of cards on Android again: it asked for them without its access.

### Apps and skills
- **You are told when an app or a skill you use has a new version**, once for each version, if you can take it.
- **The window of an update says what changes**: the notes of every version it goes through, and only what the app may do in addition.
- **An app can change its identifier.** You see it as an update: your data, your keys and your settings follow. The example apps
  go from `org.bragnan.examples.*` to `com.bragnan.examples.*` this way.
- An app without a screen has pictures too: an answer that uses it.

### Topics
- **Bragnan learns from the topics you choose.** Move a request to another topic, or leave it where it is when another one is
  proposed: the next similar request goes to the right place. In **My Bragnan → Assistant**, see what it learned, remove
  a line, or turn it off.
- **A note about a topic that you close stays closed**, after an approval, the menu or a new visit. A request that goes on in
  the topic it was in, such as a button of an answer, says nothing any more. The phone app can close these notes too.
- **It learns from the rest too**: the folder you choose for its files, the list, the labels and the priority of its tasks, what
  you change in an email before you send it. When you approve the same tool each time, or never open a kind of message, it
  asks once whether to stop. In the same place, tick what it may learn from.
- The buttons under an answer say what they do: put it back, move it to a topic by its name, **Choose an existing
  topic…** or **Create a new topic…**. The phone app has them all too.

### Moving from another assistant
- **I come from another assistant**: a button under the greeting, on the web and on the phone, opens the import until you brought
  something or asked your first question.
- **Twenty more assistants**: Claude, Gemini, Grok, DeepSeek, Mistral, Perplexity, OpenBot, Open WebUI, LibreChat, LobeHub,
  AnythingLLM, Jan and others, besides OpenClaw, Hermes Agent, Claude Code and ChatGPT. Choose yours in the list to see where
  its data is.
- **See everything before it is imported**: a card for each kind of thing found, with how many there are and where they go.
- **Choose what comes**: untick a card, and import it later from the same archive if you change your mind.
- **Conversations come whole.** The parts that the other assistant had cut up are put back together, with their formatting, their code,
  the steps of each answer and the files. Read and search them all under **My Bragnan → Import**.
- **Automations, tasks and projects come too.** Automations arrive paused, so that nothing runs twice.
- **Watch the steps**, close the window, come back to it: the import goes on by itself, and goes on from where it was if the server stops.
- **Nothing is lost without you knowing.** Everything is counted at the end and compared with the archive, and the archive itself is
  kept, encrypted, until you delete it.
- **On your phone too**: open the archive in the phone app, choose what comes and follow the steps.
- **Years of use fit**: archives up to 8 GB, and links in the folder no longer refuse the whole of it.
- **Undo an import** with one button: what it brought goes away, what you did since stays.

### Font
- **Inter comes with Bragnan**, on the web, in the browser extension, on the phone and on paper: the app looks the same on every
  computer, and downloads nothing from another site. Arabic, Hindi, Armenian, Georgian, Chinese, Japanese and Korean keep the
  device's own font.
- **Zeros are slashed everywhere**, so that a 0 is never read as an O.

### Languages

- **One word for one thing, in all 21 translations.** More than 5,000 texts were corrected. A text that says
  where to go now gives the screen the name its menu has, and the web, the phone and the emails say the same thing with the
  same words. In French, online drives are no longer called disks.
- In Arabic, the arrows of a few screens point the right way: the pictures, the helpers, the editor of files.
- Every language is written with its own signs: quotation marks, the apostrophes of French and Ukrainian, the spaces of
  French, the full stop of Armenian. Counts take the right form in Arabic, Russian and Ukrainian.

## 0.9.1 — 2026-12-23

### Requests and settings
- **A long dictation follows your last words** instead of stopping at four lines; when you stop, the cursor is after them.
- Five steps of a request are in sight instead of six, so that their titles have more room.
- The programs Bragnan writes are shown with their colours and a button to copy them.
- **Memory search says what each choice changes**: what is found, who reads your texts, and the memory it takes.
- The choices of a screen (List, Board, Calendar) stand in the middle of their button.

### Apps and skills
- **The page of an app or a skill of the catalog opens again when the catalog is slow**: one more try, then the real reason with
  **Try again**. "No longer available" is said only when the catalog says so.
- **Pictures of the catalog show up**: your server asks for a few at a time and keeps them. One that is missing leaves a drawing instead of
  a broken image.
- **Authors are told of a decision.** When the public catalog accepts or refuses what you sent, a notification says so, with the
  reason of a refusal.

### Connected APIs
- **A word before the key.** Your assistant can now call APIs that want one, like Discord bots (`Bot`): it had no way to
  send it, and the API answered 401. The space after the word is added when it is missing, and the form shows what is sent.
- **Check really checks.** An API you described yourself is now asked too. It says that the key works, that it is refused,
  or that the API answers without telling. Give a **test address** to be sure.
- **Your key, in one place.** A connection says in which item of your vault its key is, with a link. A new key replaces the
  old one there, and a key you already have is never saved twice.
- **What your assistant proposes is under its answer**, and in your notifications. Accept it there with one button: the card
  says where it goes and what it may do, and asks for the key when one is missing. Or read everything first.
- **Requests for approval you can read**: each thing under its name, code as code, whole, and the name of your key.
- **Used by**, on each item of the vault: the APIs, automations and other places that sign in with it.

### Phone app
- **Try it without a server.** **Try the demo**, on the first screen, opens the app with fictional data: requests, steps,
  charts, an inbox, tasks, files and memory. **Leave the demo**, at the top of every screen, takes you back.
- Ready to be built for the App Store and Google Play. It is not there yet.
- A build of the app for Android no longer stops when it opens, and asks for fewer permissions.
- When your instance does not answer, the first screen says so, with a button to try again.

### Shortcuts at the top
- **Your own shortcuts.** In the menu of your avatar, an eye at the end of each row adds it to the bar at the top, between the
  search and the notifications, or removes it: a screen, a workspace, the theme, signing out. Kept with your account, on every
  device. Bragnan and the terminal can change them too.

### Code sandbox
- **Its limits are in the app**: how many programs and workshops at the same time, their memory, processors and disk space, in
  **Administration → Instance**. What is recommended for your server is always beside the field; left empty, a limit follows the server.
- A field says when everything open at once would take more memory than the server has, and you are told once when your server
  changes and another limit is recommended. Limits already set on the server stay, and the app says so.

### Demo
- **An inbox and files to try**, on the web too: an action to allow or to refuse, reminders, and documents in folders, which open,
  can be changed, moved, and saved on your device.
- The bubble beside the sphere keeps its round corners when the demo is shown inside another page, as on bragnan.com.

## 0.9.0 — 2026-12-23

### Hologram
- **The sphere projects what it is doing.** While Bragnan works, a light rises from the sphere and shows it: searching,
  reading, writing, sending, filling your calendar… With several actions at once, the others are behind.
- **The real picture when there is one**: the page its browser is on, and the image it has just made.
- Hover it to know what it is, click it to open the real place. Turn it off in **My Bragnan → Profile**, or ask Bragnan to.
- Drawn by your device: it costs your server nothing, except a picture every two seconds while you watch its browser.

### Light theme
- **A morning sky.** The sphere keeps the colours of its night on a sky of blue, lilac and peach, and what Bragnan knows
  floats around it as real little planets, with their colours, a reflection and a shadow. On the web, the sign-in pages and the phone.
- Small grey texts are darker, and easier to read. The dark theme does not change.

### Answers
- **Cards you can use.** Things to choose, buy or compare come with a small or a large picture, buttons, and how many of
  each with **- 2 +**; the total and the rest of the answer follow at once, and **Send my choice** sends it back.
- **A page to keep.** An invoice, a quote or a list is shown as a page that follows what you change, to print or save as PDF.
- **Shown when it helps, without asking**: the assistant is told which situation calls for cards, a chart, steps or a map,
  and which for none.
- Pictures of web pages are fetched once by your server, checked and kept with the request: your browser never calls the site.
- An answer stopped in the middle of a view no longer says "Drawing…" for ever, and the map of a request's steps in **Activity**
  is no longer empty at times.

### Phone app
- **The same sphere as on the web**, which turns under your finger, with the light that shows what Bragnan is doing.
- **The same message box**, its buttons in the same places: photos, camera, files, deep research, the model, a budget and a time
  limit, dictation, a whole conversation by voice, and your recent requests.
- **The steps of a request, done and to come**, each opening in full, with pause and resume.
- Tabs with icons, their names as a setting, and a guide on the first visit.
- It is not in the stores yet. To run it from the source: `make mobile` with your own phone, `make mobile-android` with an emulator.

### Topics
- **Each request finds its topic by itself.** Ask about your car after your holidays, and it goes to the topic of your car, or
  opens one, even with the card of your holidays open. The bubble says where it went, with a button to put it back.
- **"New topic" recognizes one you have**: the request joins it, and you can give it a topic of its own.
- **A request sent from an empty screen stands alone.** It used to go on with the last conversation.
- In **My Bragnan → Your assistant**, choose between moving, proposing first and never; administrators choose for those who
  chose nothing. In the terminal, `/move` undoes it or files the request elsewhere.
- Merging or splitting topics now moves their cards on the home screen too.
- A new topic's title is in the language of your message.

### Every request
- **See every request**: a new window, above the cards, with all your topics as a table, cards or bubbles, whatever their age.
- **Find a request again**, by its words in the question and the answer, or by telling Bragnan what you remember of it: it looks and
  says why each one fits.
- **Finished requests stay beside the sphere** until you put them away. They left after a day; in **My Bragnan → Profile**, choose a
  time, now up to three months. Older ones load as you go down.
- On the phone, a search and the older requests are in the list. In the terminal: `bragnan requests topics`, `search` and `find`.

### Helpers
- **See the helpers of a request around the sphere**: a flame for each, which moves while it works and says what it does when you point
  at it. Past twelve, they become one crown with their number.
- **A window for all of them**, as a network or a table: what each was asked, its actions, context, tokens, cost and time.
- **Stop one helper alone.** The request goes on without it, and its answer says what is missing.
- In the terminal: `bragnan requests helpers`, and `--stop 3` for the third one.

### Server activity
- **What the server works on**, in Administration → Server activity: requests, jobs, browsers, updates and backups, for whom,
  since when and how long that usually takes, with a button to stop each. What is in them is never shown.
- **What uses the machine**: processor, memory, disk and graphics cards, with the containers that use the most.
- **Told when something drags on.** Past twice the usual time, a notice in the corner offers to stop it or to look. Anyone
  whose own request is that slow can tell the administrators from its bubble.
- A stopped job always gives its place back, even when it no longer answers. In the terminal: `bragnan admin work`.

### The count of installations
- Bragnan now asks whether your installation may be counted: once a week, a random number made for this only and the version,
  nothing else. **Nothing is sent until someone answers**, and an update never turns it on: Administration asks you once.
- Administration → Updates shows exactly what is sent, where and when, and turns it off. The installer has `--no-count`.

### Private requests
- **Ask privately, like in a private window of a browser.** The menu beside the send button has two more ways to send: with what
  Bragnan knows of you, or without anything about you. Nothing is remembered.
- **It stays beside the sphere until it is deleted**, on a darker card that fades as its time runs out and says how long is left. The
  button above the list hides these cards, and administrators can hide them for everyone. The sphere closes around the icon of a
  private conversation while it is on screen.
- **The conversation deletes itself** 24 hours after its last message, whole. **Delete now** does it at once, and administrators choose
  between an hour, a day, a week and 30 days in **Administration → AI models**.
- The Memory screen lists those that are still there. On the phone, the button is under the message; in the terminal, `--private`,
  `--private=blank` and `bragnan private`.
- **Private mode**, in Memory, is now called **Remember nothing for now**: that is what it does, for the whole account. It now deletes the steps and the log of a request with its messages. The answer stayed in the log.

### Your name
- **First name and last name are apart.** Bragnan calls you by the first. Existing names are split at the first space, without losing
  anything: correct yours in **My Bragnan → Profile** if needed. The last name is optional.

### Updates
- **Corrections install themselves at 3:00**, after a backup, where the Update button works. In **Administration → Updates**, choose
  which versions and the time, or none. Instances that already exist are told a day before.
- **Nothing under way is lost by an update or a restart.** What runs has time to finish, and the rest goes on afterwards
  without having lost an attempt.
- **Every page says what is going on**, waits, and comes back by itself on the new version. The message you were writing is kept.
- **Restart Bragnan or the whole server** from **Administration → Server**.
- **Backups are kept by number, age and total size**: choose the three in **Administration → Server**.

### Search
- **Three more services for searching the web**: Firecrawl, Perplexity and Serper, with your key.
- **The search engine is there from the start**: an install without questions brings SearXNG, which needs no account. With questions, the
  installer still asks. `--no-search` leaves it out.
- **Search in memories by meaning can be chosen in the installer**, which downloads its model in the background.
- **The first steps in the browser ask for both**, when the installer did not.
- Install or remove the search engine where you choose the service, in **Administration → Connected services**.
- **The science kits chosen in the installer are installed** when the first account is made in the browser. They were forgotten.

### Invitations
- **Bragnan sends the invitation by email**, when the server has an outgoing email. You still see the link, to give it yourself.
- **Send again** and **New link**, beside each waiting invitation. A link could not be shown twice, so a lost one meant inviting the
  person all over again.
- Each waiting invitation says what the person joins, until when, and whether it was sent by email. The form says why your personal space is
  not in the list, and takes you to a new shared space.

### Approvals
- **Similar requests come together**: five pages to open make one card, to answer at once or one by one. They came one after the other,
  and Bragnan stopped at each.
- **"Allow" has an arrow**: this time, until this request ends, for an hour, or always, for everything of the same kind: any address, not
  only the site on the card. In the app, on the phone and in the terminal.
- **Permissions lists what your answers allowed**, with a button to take each one back.
- **Permissions can be searched**: every action is under its subject, and a search or a filter (subject, risk, what happens now, your own
  rules) finds the one you want. It was one long list.
- **When Bragnan keeps asking for addresses because nothing lets it search the web, the card says so** and takes you to the setting.
- An answer for a limited time no longer erases your own "Ask" rule for that action when it ends.

### Fixes
- **The worker no longer runs out of memory** when it chooses its tools with the memory search model of your server. It read all of
  them at once, went past its 2 GB, and was stopped again and again.
- The bubble beside the sphere and its arrow are one shape, in one colour.

## 0.8.2 — 2026-12-23

### Your server
- **Bragnan no longer wears out the server it runs on.** With an old gVisor, such as the one in Ubuntu's packages, each program of the
  code sandbox failed to start and left a process behind, and Bragnan tried again without end, until the server stopped answering.
  Now it tries a few times, turns the sandbox off, shows the exact error in **Health** with what to do, and tells administrators once.
  If this happened to you, see [When nothing starts](https://github.com/ndnci/bragnan/blob/main/docs/operations/sandbox.md#when-nothing-starts).
- **Everything Bragnan tries again by itself now stops at some point**: mailboxes, memory indexing, kits, downloads, automations.
  **Health** lists what was given up, with a button to try again.
- **The installer starts a real container with gVisor** before it turns the sandbox on, and at each update. It replaces the outdated
  package of Ubuntu and Debian, and never takes it again.
- **When the server is overloaded or short of memory, Bragnan's optional work waits**, and Health and a notification say so.

## 0.8.1 — 2026-12-22

### Requests
- **Stop stops at once**, even in the middle of an action, and the button says that it is stopping. It was only heard
  between two steps, so a request reading slow pages went on for minutes, and one whose server had restarted meanwhile
  went on being shown as in progress for good.
- **Pause, and "give me what you have", no longer wait for a whole list of actions**: they take effect after the one in
  progress.
- **One person's long requests no longer hold up everybody else's.** The server worked on four things at a time, whoever
  asked; it now works on twelve requests, four per person at most, apart from its own upkeep.
- **A budget is followed, or the request says that it cannot be.** With a model whose price is not known, nothing counted
  against the budget, and the request went on spending. It now pauses and tells you. What OpenRouter says a call cost is
  counted.

### Web pages
- **A request's browser closes as soon as the request ends.** It stayed open for five minutes: after two requests on the web,
  a third was refused, and on a small server programs were answered "the sandbox is busy" meanwhile. One you are
  driving yourself stays open.
- **"Watch the browser" is only there while there is a browser to watch.** While it starts, the window waits for it
  instead of saying that it is closed. Afterwards, the request shows the pictures kept of it, when you keep them.

### Updates
- **The version you just installed is no longer offered to you.** What the previous version had found was shown as it
  was; the new one now looks at the list by itself when it starts.
- **Check now waits for the check to end** and says what it found. It used to give the button back at once, with the old
  result still on screen. A list that does not answer is asked for three times.
- **While a new version is being published, Bragnan says so** and looks again a quarter of an hour later, instead of
  announcing that the list cannot be reached. A release becomes the latest one once everything it needs is there.
- **One card per version**, with its date, and the newest marked. What each one changes is behind its Changelog button.
- **Backups made by an update take the place of the oldest ones**, like the others. They piled up.

### Screens
- **In My Bragnan and Administration, the list of sections stays where it is** when you open one. It has its own scrolling,
  and the section you are on is in sight after a reload.
- **The bubble of the assistant has its arrow again**, towards the sphere.

### Voice
- **Click the microphone and take your time**: it listens until you click Finish, pauses included. **Hold it** to speak only
  while you press. Conversation mode still ends at a pause.

### Settings of the server
- **Search on the web asks only for what the chosen service needs**: no key field for SearXNG, and no service saved
  without its key. The search engine chosen at the install can be changed in the app; it was locked.
- **The memory search model in use can be removed.** The window says that search then uses words only.
- **Internet access for programs says what each choice means**, and says "All sites" when the sandbox has no limit.
- Scientific papers says why it is on from the start. The button that copies an invitation is as tall as its link.

## 0.8.0 — 2026-12-22

### Apps
- **Your assistant reviews the security of an app before you publish it.** It reads every file and says what could
  harm the people who install it: permissions the code does not need, data sent elsewhere, keys left in the code,
  hidden code, orders given to an assistant. Each finding says where it is.
- **Something critical blocks publishing** until it is fixed, the app built again and reviewed again. The
  catalog's reviewers receive what the review found.
- The review uses your assistant's model, like a request. Ask your assistant to publish an app, and it starts the
  review by itself. An app published from the command line is not reviewed this way.

### Installer
- **A Docker without root works with the code sandbox and the manager.** They could not reach it: the installer
  now finds its socket and the group that owns it. gVisor has to be registered by hand there, and the limits set on
  the whole Docker: see Docker without root, in the code sandbox's guide.
- `BRAGNAN_CLOUD_DOMAINS_URL` in `.env` now reaches the server. It was ignored.

## 0.7.0 — 2026-12-22

### Files
- **Edit a text file in Bragnan**, or write a new one, without downloading it. The editor suits the file: a
  plain page for a note, Markdown with its result on the side, code with its colours and numbered lines.
  Each save is a new version, what is not saved is kept if you leave, and Bragnan asks which one to keep when
  someone else changed the file meanwhile.
- **Your assistant writes text files too**: ask it to correct a note, complete a list or write a new file. The
  version before is kept. It never changes a file you shared by a link.
- **On the phone**, text files open in a plain editor.
- The text of code files (JSON, HTML, scripts…) is shown in their preview.

### Talking to your assistant
- **Refresh the page or close the browser whenever you like**: the request goes on, as before, and what was
  already written of the answer is now there when you come back.
- **The end of an answer stays in view while it is written**, until you point at it, select some of it or scroll
  away. Two arrows at its corner go to its start and to its end.
- **Send as a new topic**: with a request on screen, the send button has an arrow with this choice. "New topic"
  left the **+** menu.
- **One full screen button**: the one beside the sphere's words opened the details of the request. It is now in
  the bar of the answer, with a mark of its own.
- **Several requests at once no longer mix.** A request could read the message of another one asked after it, answer
  that one too, or lose its tools after an approval. One you stopped is not taken up by the next.
- **A long answer is written to its end.** It stopped in its middle, without a word, at the longest a model
  writes in one go; it goes on now. A model that thought so long that nothing was left for its answer is asked
  again with more room, instead of ending with "an empty answer".
- The sphere speaks in a softer bubble, without an edge or a tail.

### Questions
- **Your assistant can recommend an answer**: it comes first, with that word, on the web, on the phone and in
  chat apps. **Another answer…** lets you write your own.
- In a form, a few options are all in view, as radio buttons or boxes to tick, instead of in a list to open.

### Your assistant knows Bragnan
- **Ask it what Bragnan can do**: it knows every feature, whether it is ready, off or not set up for you, and how to
  get it. It no longer says that something is not possible when it only has to be turned on.
- **Its answers link to the screens of the app**, which open in place. From a chat app, the link opens your
  Bragnan.
- **Administrators change settings of the instance by asking**: file sizes, retention, limits of requests and
  others. The assistant asks each time, with the value now and the new one. What needs a key or a password
  stays on its screen.
- When web search, voice, a chat app or a science kit is missing, it offers to ask your administrators, as it did
  for the code sandbox.

### Bragnan in a terminal
- **`bragnan` on your computer** (Linux and macOS): a conversation, `bragnan ask` with what a pipe gives it, the
  actions as they happen, approvals answered where you write, your requests, inbox, memory, files, tasks and
  settings, and the settings of the instance for administrators. Pair it in My Bragnan, Devices.
- `bragnan files edit` opens a file of Bragnan in your own editor, and never saves over a newer version.
- `bragnan api` finds and calls anything else the app does, and `bragnan places` says what does the same as each
  screen.

### 3D and physics
- **An answer can show a 3D scene**: a part, a robot or a simulation that you turn around, bring closer and play back,
  on the web and on the phone. Chat apps get a picture of it, with the way each thing went.
- **Files opens 3D models**: `.glb`, `.stl`, and the scenes your assistant makes.
- **A new kit, Physics and robots**: MuJoCo simulates objects and machines that move, fall and touch. Its skill shows the
  result as a scene, and says what the simulation assumes.
- A video of your Files plays inside an answer, where only pictures were shown.

### Training
- **Train a small model on one of your tables**, in My Bragnan, Training, or by asking: who will leave, a price, a
  duration. It runs on your server, without internet, in a workshop of its own.
- **Its report says first whether it does better than a guess**, measured on rows it never saw, then where it is
  wrong and what it relies on. It warns when a column gives the answer away.
- Ask it for a few values or a whole table. The model is an ONNX file in your Files, for other programs too.
- **Teach a small language model one task**: your main model writes examples, you read and correct them, then a
  service trains it. Administrators set up Together AI, or a LocalAI of theirs with a graphics card, in Administration,
  Connected services. Nothing is sent before you confirm, nor started above your limit and the monthly one. Not
  confirmed on a real account yet.
- **Have a robot learn in a simulation**: balance a pole, swim, run, hop or walk, by trying thousands of times on your
  server. Watch how it progresses, then one of its tries in 3D, and see whether it holds when the world changes a little.
- The Machine learning kit has a new version, which training needs: update it in Administration, Science kits.
- **Science kits** opens while a kit is being installed. It could answer an error until the end.

### Learning
- **What your assistant learns is used without waiting for your approval.** Where it is careful, two things
  still wait for you: what it learned after reading a web page, an email or a document, and changes to a skill you
  wrote. Where it is free, nothing does (new level **Apply everything**). Each change is in your inbox
  and in Skills, Learned, where you can undo it. **Propose** and **Off** remain, for the instance and for each
  person. An instance that saved a level keeps it: choose the mode again to follow it.

### Approvals
- **Fewer questions about addresses.** Once a request has read something from outside, an address you wrote
  yourself opens without asking. For one that your assistant makes up, you can accept the whole site for the
  request.
- **What your assistant does on a web page is asked in a sentence**, in your language, with the site: "Your
  assistant wants to click “Submit order”", instead of the call as code. Opening a page shows its address.
- **Opening an address has its own line** in Administration, Autonomy, apart from sending something out. It
  starts as your instance had set both.
- An answer to an action asked because of outside content no longer offers "Always" or "For 24 hours", which had
  no effect there.

### Web search and the sandbox
- **The installer offers a search engine**, SearXNG, which needs no account, and your assistant uses it at once. Before,
  it also had to be chosen in Connected services: an update turns on the one that was installed and never chosen.
- **Your assistant always has its web tools at hand**, in whatever language you ask, and no longer has to look
  for them first.
- **A sandbox that starts nothing is said**: in Administration, Health, before anyone needs it, and in the answer
  of a request, which no longer takes it for a problem of the website or of the program.

### Installer
- **Behind Cloudflare, Bragnan sees the visitors' own addresses** in the list of sessions and for the
  limits on sign-in attempts, not Cloudflare's. Administration, Network and trust has a new setting for it, and for
  other proxies with a public address. A file Cloudflare refuses is said to be too large.
- An update reloads Caddy when its `Caddyfile` changed.

### README
- **The README is in every language of the app**, from a menu at its top, and its pictures show more of Bragnan: a
  visual answer, the steps of a request, 3D, training, skills and autonomy.

## 0.6.1 — 2026-12-22

### Administration
- **Commands to run on the server can be copied**, and are complete. For the code sandbox, Server shows
  the whole command, with the folder of the install and `sudo` when it is needed, instead of a
  hint that went away with the pointer; it says where to run it.
- **Backups** shows how many are kept on this server, instead of always "seven". The voice models screen opens
  Server, which installs the voice service, instead of naming variables.
- **The limits named in the texts are the ones applied**: 47 numbers were written by hand in every language,
  and could go on saying an old one. They now come from one list, checked against the code, and are written
  as each language writes numbers.
- The name Bragnan is written the same in every language: Arabic, Hindi, Armenian, Japanese and Korean
  spelled it several ways in their own letters.

### Talking to your assistant
- A request's card opens wherever it is clicked. Clicking its title or its text did nothing: only the
  arrow worked.
- **Choose a model** is one list, by provider, with its own search, like every other list.
- Two quick clicks on **Next steps** go two pages further, instead of one.
- A file dropped on a folder of **Files** goes there only, and no longer to the message box as well. A
  text can be dragged into the message box.

### Security
- **Addresses the outbound guard missed**: requests to a few special-use ranges (deprecated IPv6
  site-local, IPv4-translated, Teredo, ORCHID, segment routing, and `192.88.99.0/24`) are now refused
  like the other addresses that are not on the public internet. IPv6 works by allowlist from now on.
  Cloud metadata addresses are refused in every IPv6 form too, also where private addresses are
  allowed. Reported by Rein.

### Topics
- **A new topic always gets a short title**: without a light model, or when you choose the model of a
  message, the model that answered gives it. It kept the first words of the message before.
- **Your assistant can rename the topic** you are talking about: ask it for a title, or a better one. The
  card, the history and the details of the request follow at once.

### Installer
- **gVisor installs again on Debian and Ubuntu.** apt could not read its signing key and called the
  repository "not signed", so the code sandbox stayed off. Where Google refuses the server's IPv6 address
  (403), the archive is taken over IPv4. A source that does not work is no longer left in `/etc/apt`,
  where it broke every `apt update`; running this installer removes the one left by an earlier try.
  To turn the sandbox on: `sudo /opt/bragnan/install.sh component add sandbox --install-deps`.
- **The DNS records to create** are shown with the server's own values when the domain does not point to
  it yet, with the choice to look again or go on. An old `AAAA` record and Cloudflare's proxy are
  recognised.
- The warnings are listed again at the end, and `curl: (23)` no longer appears after an install.

### Approvals
- **What an approval asks is written in words.** When your assistant asks for a feature that is off,
  the card gives its reason and says what approving does, instead of showing the call as code. The
  Inbox names the action in your language.

## 0.6.0 — 2026-12-21

### Install on Coolify, Dokploy and OpenShip
- **Templates without scripts**: what was a shell script in the database service (the vault key, the
  roles of the database) is now `bragnan init`, in the server image, run once before the server. A
  template is only a list of containers, volumes and variables, and is shorter.
- **The code sandbox on Coolify and Dokploy**: turn it on with `COMPOSE_PROFILES=sandbox`, once
  `install.sh host --sandbox` has installed gVisor on the server; it prints the one value to set.
- Updating from an older template keeps the data and the vault key. Mail, single sign-on and upload
  limits set in the platform's variables are now set in Administration; on Dokploy, add the new
  token lines of `template.toml` (docs/operations/platforms.md).

## 0.5.0 — 2026-12-21

### Languages
- Counts read correctly in Arabic, Russian and Ukrainian everywhere: 22 texts used one plural where
  these languages have three to five.
- **Your assistant speaks your language in chat apps** too: what it says by itself in Telegram and
  WhatsApp (linking, approvals, done, stopped) was in English only.

### The assistant
- **It learns from its requests**: after a hard one, it keeps what worked as a skill, corrects the skill
  that led it wrong, and remembers short lessons. By default nothing changes until you approve it;
  administrators can let it apply what it learned at once, and each person can choose to be asked first or
  not to learn at all. What comes from outside content, and changes to skills you wrote, are always
  proposed.
- **Skills have a history**: the last fifty texts with what changed, who changed it and why, each one a press
  away from coming back. Each skill says how many requests followed it and how many finished well.
- **Past conversations are found by meaning too**, not only by the exact words.
- **Deep research**: turn it on for a request in the **+** of the composer, or let the assistant turn it on
  when a request turns out bigger than it looked; it says why. The request may then work much longer, sends its
  helpers side by side, tells you how it is going, and takes notes of its older work.
- **A budget and a time for one request**, in the **+** of the composer, changed at any time in the request's
  details, which show what it spent.
- **At a limit, a request you wait for pauses** with everything it found, instead of ending with a summary:
  give it more, change its budget or its time, or ask for what it has. The limits of a request are now
  settings, in Administration → Shared models.
- **Science kits** for the workshop: data and statistics, mathematics, R, machine learning, 3D and CAD,
  fluid simulation (OpenFOAM), chemistry, biology, medicine, maps, finance, optimisation, astronomy,
  image and signal, and writing (LaTeX, Pandoc). An administrator installs one in **Administration →
  Science kits**, which says how well each fits on the server; everyone's workshop has it at once, with
  two skills to use it. None is installed by default; the installer asks.
- **Series of runs**: the assistant runs one computation for many values at once in the workshop, side by
  side on the server's processors, and shows the results in a table.
- **It searches the web and scientific papers.** Web search goes through SearXNG, an optional part of
  your server (`./install.sh component add search`), or Brave Search, Tavily, Exa or Kagi with your key,
  chosen in Administration → Connected services. Papers come from arXiv, Europe PMC, Crossref, OpenAlex and
  Semantic Scholar together, without any key.
- **It reads pages and documents**: the text of a web page, a PDF, a Word, Excel or PowerPoint file, an email,
  yours or one it found, in parts, instead of their raw bytes. After reading outside content, opening an
  address that no search or page gave it asks you first.

### How free it is
- **Three modes**: careful (it asks before every sensitive action, as before), free for administrators, or free
  for everyone. Choose in the installer (`--mode`) or on the first visit; change everything later in
  Administration → Autonomy, which says what a mode would change before you apply it.
- **What always asks**, even where it is free: paying, using a secret of the vault, deleting for good, and
  sending something out after reading a page or an email. An administrator can take each one off, after reading
  what it risks.
- A role can be more careful or freer than the instance, and the rules you set in Permissions always
  come first. Existing instances stay careful.

### People
- **Roles**: each person has one, which says what they may do, what they may use and how much they may spend.
  Six come with Bragnan (owner, administrator, manager, member, restricted member, guest) and never change;
  duplicate one to write your own, with 26 switches and limits over a period, for a request and at once.
  Give it in Administration → Members or in an invitation, never more than your own role allows.
- The assistant, automations, API tokens, share links and other programs follow the role, at once.
- Whoever set the instance up is now its owner; other administrators stay administrators, everyone else is a
  member, with the same rights as before. If no owner can sign in, `bragnan admin give-role` gives the
  role back from the server.

### The interface
- **Answers you can see and use**: charts, tables to sort and save, key figures, steps, timelines,
  calendars, cards, diagrams, maps, quizzes… 26 kinds, chosen by your assistant or asked for. Sliders
  change the figures, charts and sentences of the answer as you move them; a form or a choice answers with
  one press. The phone app shows all of them; Telegram and WhatsApp receive charts as pictures and
  choices as buttons.
- **Several requests at once, each in sight**: a card per topic beside the sphere says where it is at,
  with its steps in miniature. Its arrow brings it back, and your next message goes on with it. A
  question on the same topic joins its card. Finished ones leave a day after you read them (your choice,
  from one hour to one week) and stay in your recent requests. On a phone, they open from a pill above the
  message box.
- New topics get a short title of their own instead of the first words of your question.
- Answering no to a question with Escape closes the question alone, not the window behind it.
- **My Bragnan → Chats** shows the steps to link a chat, how long a chat app lets your assistant answer
  after your last message, and what to send there to unlink; those who set up chat apps see the ones
  the server could add.

### Chat apps
- Every chat app is now a module of one registry, with one webhook address pattern
  (`/api/v1/channels/<app>/webhook`, the same addresses as before for Telegram and WhatsApp) and a
  new `GET /api/v1/chats/channels`; `GET /api/v1/chats` returns the links only. This prepares many more
  chat apps.
- **Discord, Slack, Mattermost, Rocket.Chat, Zulip and Matrix**: people talk to their assistant
  there too, answer its questions and get notifications. None of them needs this instance to be
  reachable from the internet: the worker keeps a connection open or asks for new messages. Where
  an app has no buttons, the answers of a question are numbered and the person replies with the
  number. Matrix reads conversations without encryption only. Not confirmed yet with real
  accounts.
- **Microsoft Teams, Google Chat, Messenger, LINE, Viber and text messages (SMS, through
  Twilio)**: the same, for an instance reachable from the internet over HTTPS. Each call is checked
  (tokens signed by Microsoft and Google, signatures of Meta, LINE, Viber and Twilio), and
  Administration shows the address to give each service. By text message, people unlink with the
  word `unlink`. Not confirmed yet with real accounts.
- **Signal, IRC and XMPP**: Signal through the optional Signal service of the server
  (`install.sh component add signal`), linked to a phone in Administration with a QR code; IRC as a
  bot signed in to its account, answering people signed in to theirs, its messages marked `[AI]`;
  XMPP as an account of any server. None needs this instance to be reachable from the internet.
  Not confirmed yet with real accounts.
- **Nextcloud Talk, Zalo, Feishu / Lark, WeCom and DingTalk**: a Talk bot people turn on in a
  conversation of their own; a bot of the Zalo Bot Platform; a bot of an app of the organization on
  Feishu or Lark, its calls encrypted and signed; WeCom's intelligent robot and DingTalk's robot,
  connected from the server, so that they need no public address. Not confirmed yet with real
  accounts.
- **Notifications in ntfy, Gotify, Pushover, or at an address of yours**: once an administrator
  turns them on, each person says in My Bragnan → Chats where their notifications go: an ntfy
  topic, a Gotify application, a Pushover key, or an address called with a signed webhook (Standard
  Webhooks), whose secret is shown once. What they give is kept sealed, like a secret. ntfy, Gotify
  and Pushover are not confirmed yet with real accounts.
- A guide page for people, **Chat apps**: linking, approving, the 24-hour windows, unlinking and
  the apps that only receive notifications. The README and the feature overview list the chat apps,
  visual answers, learning, roles and autonomy, deep research and science kits.

## 0.4.0 — 2026-12-20

### Languages
- **Bragnan speaks 22 languages**: Dutch, Portuguese, Swedish, Danish, Norwegian, Finnish, Chinese,
  Japanese, Korean, Arabic, Hindi, Azerbaijani, Armenian, Georgian, Turkish, Russian and Ukrainian
  join English, French, Spanish, Italian and German. Everywhere: the web app, the phone app, the
  browser extension, emails and notifications, the assistant's answers and the installer.
- In Arabic, the whole interface reads from right to left.
- Twelve more voices can be installed on the server: Dutch, Portuguese, Swedish, Danish, Norwegian,
  Finnish, Turkish, Russian and Ukrainian.

### The interface
- **The logo of each service beside its name**, wherever a list asks you to choose one or a screen shows
  one: model providers, subscriptions, outgoing email, calendar servers, the assistant an import comes
  from, the password manager an export is for, the network of a card, the browser of a device.
- **The search window is one field and its results**: no title above it, and neither the field nor the
  line under it changes when you type.
- Signing in with Microsoft to add a mailbox no longer shows Google's logo.
- **A request shows its steps**: understanding, what Bragnan does, the answer, as big icons with a
  short title and a few words, changing as its plan changes. With many steps, the row follows the
  one under way.
- **The sphere says what it is doing and what it needs from you**: approve, refuse, resume or take the
  browser over right beside it, while the step it waits at blinks softly.
- **The answer is a card**, and takes the whole window with one button. Once the request is over, its
  steps are at the top of the card, shown or put away as you last chose, for every answer and on all
  your devices.
- **Answers are laid out**: headings, lists, tables, ticked boxes, coloured code with a button to copy
  it, formulas and pictures of your Files. On the phone too, and in Telegram and WhatsApp with their
  own bold, italics and code instead of asterisks.
- **See everything** opens the details of that request alone: its map or its timeline, each action with
  what it made, the memories used, the model and the cost.
- **Every screen has its own address**: `/admin/domains`, `/account/voice`, `/memory/graph`, a task, a
  file, a folder of a drive. Reloading, the browser's back button and a shared link come to the same
  place, also after signing in. An address that does not exist says so.
- **A button that leads to another screen now leaves a way back** in the window's title.
- Emails and notifications about a setting, a person or an app draft open it, instead of the home
  page. Links already sent still work.
- **Administration is in groups**, like My Bragnan: people and rules, intelligence, integrations,
  domains and email, server.
- **Every button that is only an icon says what it does** on hover, with the keyboard or by touch, and
  so do the numbers under a memory topic. Buttons beside a field are as tall as the field.
- **Lists have their own search.** Open a list, then search at its top, by any word and without
  accents; nothing is typed over what is chosen any more. Short lists go to the option a key starts.
- **The tools of a skill are chosen from a list**, by subject, each with a sentence saying what it
  does. The assistant's tools have a name in every language, in approvals and Activity too, and
  Permissions explains in that language, in full, what each may do: its limits, what asks you first,
  what is for good.
- Time zones are a list by city, with today's offset. Themes have an icon, languages their flag, and
  the language can be changed before signing in.
- Activity opens on its most recent run instead of an empty side.
- In the memory graph, the name under the pointer stays readable in dark mode.
- **In the memory graph, a topic is linked to what is filed under it**: the people, places and things its
  memories are about, and the documents added to it. Before, most topics stood alone.
- In the demo, the search finds what matches the words typed, instead of listing everything.
- The demo's account with a history has a fuller one: more topics, people, memories and documents, and
  a request that follows a plan step by step.
- **Model profiles say what they do**: in the lists, Economical, Balanced, Performance and Private each
  have an icon and a sentence. "Follow the workspace" names the workspace's profile, not the one you
  chose instead.
- **The demo speaks your language all the way**: its topics, memories, notes, tasks and places are
  translated too, and its search finds them in the language shown.
- The demo's note can be made small: a round button keeps its place and opens it again. It starts
  small on a phone and inside another site's page.
- **The pointer no longer blinks.** Bragnan's own pointer is in the page from the first paint and
  stays on every control, the sphere, switches and check boxes included; before, it appeared
  only once the page had started and some controls showed the system's pointer, so it kept
  switching between the two.
- **The menu around the sphere opens faster**, and the sphere grows back to its full size in one
  smooth movement when it is clicked under a reply.
- **A reply sits right on the composer**, without the wide gap a short reply used to leave.
- **Section names fit their list in every language** (they take two lines when they need them):
  the French name of **Memory search** no longer runs over the border.
- The demo's card is simpler: no badge, the accounts and ideas, then **Docs** and **Install
  Bragnan**.
- **The sphere says when it has no model.** It breathes a soft red, and a bubble beside it says
  that it needs a model, with a button that opens a short guide to connect one. A message sent
  before that stays in the composer and opens the same guide. The bubble also says when actions
  are waiting for your answer.
- A read the server refused (4xx) is no longer tried again three times before the error shows.
- "Drives" has its own name in French and German, no longer the same as "Storage".

### Settings of the server, in the app
- **Nothing to edit on the server any more to connect a service.** Administration has new screens:
  Connected services (Google, Microsoft, Dropbox), Single sign-on, Chat apps and phones (Telegram,
  WhatsApp, phone notifications), Limits and retention, Network and trust. Each service has its
  steps, the address to copy and a link to its console.
- **Changes apply at once, without a restart**, and are checked with the service before they are
  saved. Secrets are sealed and never shown again.
- What is set on the server still wins, and the app shows it as such. Beta versions are chosen in
  Updates.
- Where the app used to name a variable to set, administrators have a button to the right screen, or a
  link to the page of the guide.
- The official compose file now passes settings it left out, which had no effect before: Dropbox, full
  access to Google Drive, private calendar servers, accounts created by single sign-on, the owner of
  a new instance, and models supplied with the hosting.

### Models
- **Models that run on your own server.** Administration → Local models installs, with a button, a part
  that downloads and runs models there: text, code, images read and made, videos, music, sounds and
  speech. Nothing of it is installed unless you ask, and it can be uninstalled the same way.
- Its catalog has more than 1,900 models to search by what they do, and any other can be added by its
  address on Hugging Face. A face beside each says whether your server can run it, with the figures;
  one it cannot run is not downloaded, and says why.
- Once a model is there, everyone finds the provider **This server** in their lists, for answers and for
  creating. The Private profile can use it.
- **Bragnan creates images, videos, music, sound effects and speech.** Ask for it in words, or give a
  photo to change: the result shows under the answer, to see or play there, and is kept in Files.
  Bragnan asks you first, with the service, the model and the price when it is known, and checks your
  budgets.
- **Nine services that only create**: fal, Replicate, Black Forest Labs, Stability AI, ElevenLabs,
  Runway, Luma, Ideogram and Recraft. OpenAI, Gemini, xAI, MiniMax, Z.AI, OpenRouter, Vercel AI
  Gateway, DeepInfra and Venice AI create too, with the key you already gave.
- **Models for** has two groups, Thinking and Creating: choose which models draw, film, compose or read
  aloud, in order.
- Prices can be per image, second, file or thousand characters, and show as you entered them, without
  rounding.
- A video or a sound in Files can be moved through while it plays.
- **A busy model no longer ends your request.** Bragnan tries again, up to five times with growing
  waits, then goes on with your other models and providers. The sphere says each attempt and each
  switch; in private mode only your own network's models take over. An administrator sets the number
  of attempts, or turns other providers off, in Shared models.
- A request that failed has a **Try again** button, with the same message and files.
- **A request that goes round in circles finds its way out**: it stops repeating what brings nothing
  new, starts afresh once from what it learned, then asks you one question with answers to choose
  from. One that reached its limit offers **Continue**.
- **21 more model services**, without an address to type: Vercel AI Gateway (Token Pass included),
  OpenCode Zen and Go, Hugging Face, xAI, Moonshot AI, Z.AI, MiniMax, Cohere, Groq, Cerebras,
  Together AI, Fireworks AI, DeepInfra, NVIDIA, Novita AI, Venice AI, Ollama Cloud, Scaleway,
  OVHcloud and Nebius. The list is in groups, and says what a plan allows before you paste its key.
- **A wrong OpenRouter key is now refused.** OpenRouter shows its models to anybody, so any key
  passed the test; Bragnan now checks the key itself, still for free.
- Lists of models leave out those that make images, videos or speech, and know how much each model
  can read on more services.
- **Choose the model for a message.** The **+** menu of the message box has **Choose a model**:
  pick one of the models you can use, for the next message only or for every message from now
  on. A chip above the message box shows it, × goes back to your settings. A chosen model answers
  as it is, with no lighter model first. If it does not answer after several attempts, Bragnan goes on
  with your other models and says so, unless an administrator turned that off.
- Administrators decide who may choose, and which models, in **Administration → Shared models**
  (on by default for any model); each shared space can allow it for work in it (off by default),
  in **People**.
- **Code is written by the performance models.** When a request runs code, writes an app or an
  automation's program, Bragnan moves to the performance profile's models for the rest of the
  request, and a helper started for code starts there. On by default where performance models
  exist; administrators turn it off in **Administration → Shared models**.
- New in the API: `/api/v1/models/choice`, `/api/v1/admin/models/settings`,
  `/api/v1/admin/models/choice`, `/api/v1/admin/models/code`,
  `/api/v1/workspaces/{id}/model-choice`, and `model` and `workspace_id` when starting a run.
- **A key is tested before it is saved**: Bragnan asks the service for its models first (a free
  call). A refused key, or an account without credit, is never saved, and a new key never
  replaces one that works. A server of your own that does not answer can be saved anyway. The
  dialog links to the page where each service makes keys. API: `POST /api/v1/providers/test`,
  and `skip_test` on creating and updating a provider.

### Skills
- **59 skills come with Bragnan**, ready to use: sorting the inbox, preparing a meeting, a weekly
  review, a trip, a contract, a budget, a lesson to learn, code to review and many more. They stay up to
  date by themselves; one you change is left as it is, and the original can always be put back.
- **A catalog of skills**, beside yours: read every step of what others shared, install it, and approve
  it before Bragnan uses it.
- **Share your own skills** with everyone, once the catalog's reviewers have read them.
- The Skills screen has a search, and shows skills by category.

### APIs of other services
- **Connect the API of a service you use**: 51 are ready (Notion, Linear, Jira, Todoist, Slack, Stripe,
  Home Assistant…), and any other is connected with its address and its OpenAPI document, or its GraphQL
  schema. Bragnan searches what the API can do before it calls it.
- **The key stays in your vault.** It is tried before anything is saved, sent to that API only, and the
  assistant never sees it.
- **It reads, and changes nothing until you allow it** for that API; it then asks before each change.
- Bragnan can read an API's documentation and propose the connection: you see where your key would go,
  choose it and approve.

### A workshop for your assistant
- **Your assistant can install software, and keep it**: ffmpeg, pandoc, R, Python and Node.js packages, whole
  projects. It asks you first, and finds them again at your next request.
- **Never on the server.** Each person has a space of their own in the sandbox, without root, under gVisor,
  apart from their files and their vault. What runs there has no internet; installing reaches PyPI, npm and
  conda-forge only.
- **My Bragnan → Workshop** shows what is installed and the space it takes, saves the workshop before
  installations, puts it back as it was, installs everything again on a new server, or empties it.
- Off until someone needs it.

### Features that are off ask to be turned on
- **Your assistant says which feature it needs.** Internet access for programs, the browser, apps in Rust and
  the workshop stay off for safety. When a request needs one, the assistant asks: an administrator approves
  and the request goes on; anyone else sends the administrators a request, and is told of their answer.
- **Nothing to set on the server any more** for internet access and the browser: switches, sites and downloads
  are in Administration → Instance → Code sandbox.
- **Containers fit the server.** Their memory, their processors and how many run at a time follow the size of
  the server, and they give way first when it runs short.
- A program that uses up its memory is always reported as killed; now and then, Bragnan said that the
  sandbox could not run it.

### Pages and the demo
- **Each page keeps its own scroll.** Opening another section, tab, folder or detail starts at the
  top, and going back resumes where you were, also after a reload; before, the new page opened
  scrolled like the last one.
- **The demo no longer breaks when you change a setting** (a permission, for instance): every change
  is shown as on a real instance, and what needs one (a sign-in, a key, a file) says so. A file you
  pick in the demo never leaves your browser.
- The demo's requests to try, and the reply to them, are in the language shown. Its two accounts say
  what they hold, and on a phone its card is centred just above the message box.
- **The demo keeps the language it shows**: My Bragnan said "English" while every screen was in
  French, because the demo stored the new language beside the person instead of in their profile.
- **Devices lists the demo's devices**, and the list of model providers is no longer empty: the
  recording now keeps them, and the inbox and the composer's history too.
- **The calendar and tasks of the demo work any day and in any time zone**: a day or a week
  recorded for another date answers with the nearest recording, and a week never recorded is empty
  rather than an error.
- A screen the demo has no recording of says so at once ("Not part of the demo"), instead of a
  skeleton for seven seconds and then "Something went wrong".

### GitHub
- **Connect GitHub.** An administrator creates the instance's GitHub App from Administration in
  two clicks, nothing to copy; everyone then connects their own account and installs the app on
  their accounts and organizations, with the repositories they choose on GitHub.
- The assistant reads and searches those repositories, commits on a branch of its own, opens pull
  requests and comments, after you approve each change.
- **App drafts can live on GitHub**: each revision becomes one commit, never pushed over a branch
  changed on GitHub without your choice, and never with a secret.
- Review requests, assignments and mentions arrive under their own **GitHub** subject in the inbox,
  and pushes, pull requests, issues and comments can start automations.

### Virtual cards
- **The assistant can pay with a card made for one purchase**: connect your card issuer in
  Vault → Purchases (bunq, Privacy.com, Revolut Business, Qonto, Stripe Issuing, Airwallex or
  Lithic) and each card is limited to the purchase's amount and closed after the request, at the
  latest an hour after it was made. Its number is read from the issuer when the checkout is filled
  and never kept. With bunq and Qonto, which never give card numbers to a server, you fill the
  card in from their app. Every card made is listed, and you can close one yourself (ADR-0079).

### Lists
- **You choose the license of what you publish among all those that exist** (over 700), for a skill as
  for an app: each with its name, what it allows in one sentence, and a link to its text. Bragnan, the
  assistant and the catalog refuse a license that does not exist.
- **What has known values is chosen, not typed any more**: currencies, the country of a card, the model
  of a price, of the voice or of the memory, the voices of a provider (ElevenLabs' included), the region
  of a storage, the branch of a repository, file extensions.
- **Every list that can get long is searched by typing**: providers, models, people, spaces,
  task lists, calendars, addresses, voices, drives and the others; before, most of them could only
  be scrolled. Short fixed lists (priority, period, role…) stay as they were, so that phones do
  not open their keyboard for three choices.

### Memory
- **Topics are filed more reliably.** When two topics are too close to call, or a message only
  half relates to one, the light model picks the topic (or a new one) in at most 2 seconds; the
  scores decide as before when it does not answer.
- A message no longer opens a topic of its own when the embedding model is down: routing falls
  back to words with the thresholds of words.
- The evaluation measures the router on close topics too, and CI fails when routing gets worse,
  with the default local model included.

### Vault
- **Limits per card.** Under **Vault → Purchases**, each card can have what the assistant may pay
  with it per payment, per day, per week, per month and in all, in any combination. A payment
  over one is refused before anyone is asked, even with your approval; a card shared with someone
  binds them too. Each purchase now shows the card it was paid with.

### Apps
- **Administrators choose who sends apps to the catalog** (Administration → Apps): administrators
  only by default, everyone, or nobody. Each person sends at most 3 apps a day with 3 waiting for
  review, and the whole instance 10 a day with 10 waiting; the catalog applies its own limits to
  each instance on top. Submissions to a registry an instance serves itself are limited per person
  too (ADR-0077).

### Running it
- **A busy server no longer restarts its own database.** PostgreSQL took a health check that timed out for
  a crash and closed every connection. Its container now has an init process; an existing installation
  gets it with its next update.

## 0.3.1 — 2026-12-18

### Apps
- The published images come with the project's app catalog: **Apps** lists and installs from it,
  and publishing from an instance sends to it. 0.3.0 was built before the catalog was online.

### Releases
- The documentation shows a new version as soon as its release is published. Before, the build
  started by the release commit could run before the version tag existed and keep showing the
  previous version in the platform templates.

## 0.3.0 — 2026-12-18

### Domains
- **More than one domain** in **Administration → Domains**: add a domain, create the two DNS
  records shown (with copy buttons and what each one is for), and **Check now** says for each
  record whether it is found, missing or different. A verified domain sends its visitors to the
  main domain, same page; it is checked again every day, and administrators hear about one that
  stops working.
- With the installer's Caddy a verified domain gets its certificate by itself, and only a
  verified one does. Coolify and Dokploy add it when you choose **Serve on …**; behind another
  proxy the web app redirects by itself and the screen says what to add there.
- **Make a domain the main one**, after a window that lists what changes (passkeys, sign-in return
  addresses, webhooks; the old domain keeps redirecting). The manager runs the new
  `./install.sh main-domain NAME`; Coolify and Dokploy are changed through their API.
- **Use for email** offers a verified domain to the email domain's assistant.
- New guide page **Your own domain** and operations page **Domains**.

### Teams
- **Sharing a document works.** The Share switch of a document now asks which shared space to
  share it with, and its members find it and their assistant quotes it, naming the space. Before,
  a shared document stayed in its owner's private space and nobody else saw it.
- **A knowledge base for every shared space**, in **Memory → Knowledge base**: the space's
  administrators add the guides, policies and references; every member reads, downloads and
  searches them, and every member's assistant finds and cites them.
- **Word, Excel and PowerPoint files** (`.docx`, `.xlsx`, `.pptx`) are read, with their headings,
  tables, sheets and slides, in the isolated reader and within size limits.
- **Deactivate an account** in **Administration → Members**: signing in is refused, the person is
  signed out everywhere, their API tokens and share links stop working and their data is kept
  until an administrator reactivates them.
- **The audit log** in **Administration → Audit log**: who did what and when, filtered by action,
  person, result and period. It never shows what a person wrote or keeps.
- A new guide page, **Bragnan for a team**, says what exists and what is not
  there yet (SAML, SCIM, OCR).

### Development
- Test databases no longer pile up: each one carries its creation time in its name, and the first
  test of a run drops those of runs that are over. `make test-db-clean` also drops the
  evaluations' databases and leaves alone the ones still in use.
- Rust builds stay on the computer: `scripts/cargo-docker.sh` refuses to run where cargo works
  natively (`BRAGNAN_CARGO_DOCKER=1` to insist), a Claude Code hook stops AI agents from building
  in a container or keeping build output in a Docker volume, and `make doctor` reports free space,
  `target/`, such volumes and the number of test databases.
- `make dev` and `make dev-vm` end on a summary with the web app's address and, until the first
  administrator exists, the setup link (issued again at each start when needed). The processes'
  logs go to `target/dev-logs/` (`make dev-logs`, `make dev-vm-logs`); the terminal shows warnings
  and errors, or every line with `LOGS=1`.
- Screenshots are taken again whenever the web application changes, instead of at each release,
  and live on the `screenshots` branch rather than in the repository's history. A pull request
  that changes the interface shows the screens it changes (before, after, pixel difference) in its
  description, as images attached to the pull request that stay after it is merged.

### Documentation
- **Try the demo** at <https://docs.bragnan.com/demo/>: the real interface with fictional data,
  in your browser, with an account that has history and a new one. It answers from a recording of
  a demo instance made with the screenshots; what you change is gone when you leave (ADR-0047).

### Drives
- **Your own drives next to Bragnan's files**: connect Google Drive, OneDrive, Dropbox, a
  Nextcloud or any WebDAV server, and S3 buckets in My Bragnan → Drives, then choose one above the
  files in Files to browse it, search it by name, open, download, upload, rename and delete, and
  copy files into Bragnan (counted in the quota, scanned like any upload) or back. Nothing is
  synchronised (ADR-0072).
- Each drive is yours alone. An administrator can share one of their own drives with chosen
  workspaces, to read only or also to change files.
- Your assistant lists, searches and reads your drives, what it reads being treated as data,
  never as instructions; it asks before putting a file in a drive and every time before deleting.
- Google Drive uses the narrowest permission by default (only the files Bragnan put there);
  administrators can turn on full access, which a hosted service has Google verify first. A
  service whose sign-in is not set up is shown, off, with what to set.

### Home screen
- A calmer home: the sphere, a greeting and the composer. What Bragnan knows floats around the
  sphere as planets, always at the same place; what it recalls for a request lights up, and a new
  topic is born from the sphere.
- Turn the sphere with the mouse, a finger or the keyboard. Each state has its own color, light
  mode has a real glow, and a soft light follows the mouse (off in **My Bragnan → Profile**).
- The menu opens like a clock, all around the sphere, and stays open when you click near it. The
  menu of your avatar lists the same places, with the light or dark switch.
- With a reply on screen, opening the menu gives the sphere its full size back, so the places
  around it never cover each other; a window too low for the circle shows them as a list.
- A new guide darkens the screen and points at the real buttons. Ask Bragnan where something is
  and it shows you, step by step; it never clicks for you (ADR-0059).
- Settings are in two places named by who they affect: **My Bragnan** (you) and
  **Administration** (everyone). Shared models, limits for everyone, prices of shared models and
  voice models are in Administration (ADR-0060).

### Calendars
- A **Calendar** in the menu, with day, week and month views: your events and your tasks with a
  due date, in your time zone. Create, change and delete events in any calendar that allows it.
- Connect your calendars in **My Bragnan → Calendars**: Google and Outlook by signing in, iCloud,
  Fastmail, Nextcloud and any CalDAV server with an app password, and ICS links (read only).
  Choose which calendars are shown. They stay up to date in the background (ADR-0071).
- Ask Bragnan what is on your calendar or when you are free; it creates, moves or deletes an
  event only after you approve.
- For administrators: Google and Outlook use the email sign-in's app with the calendar scopes
  (docs/operations/calendars.md); `BRAGNAN_CALENDAR_PRIVATE` allows calendar servers on your own
  network.
- Repeating events are expanded by Bragnan's own RFC 5545 code instead of the `rrule` crate, which
  needed the unmaintained `chrono`. Every kind of rule works, and an event whose first date does
  not match its rule now shows that first date too, as the standard and the calendar services do.

### Interface
- Forms open in their own window when you ask for them, everywhere: limits, prices, providers,
  invitations, storage, notes, purchase rules, tokens, people, reminders. Windows keep their size
  and place from one tab to the next, with a scrollbar that matches.
- A button that is off says why, and a badge says what it means, on hover, touch or keyboard.
- Messages show at the bottom right, over every window, and never over the composer on a phone.
- Every password manager is listed in **Vault → Password managers** with what it allows: 1Password
  stays connected, Bitwarden is read directly or from a file, Proton Pass, LastPass and CSV files
  are imported.
- The setup page says when its link is missing, replaced or expired, and follows the right link
  opened in the same tab.
- How you know someone is a list in your language, and you can still type your own words.
- Statistics mention the daily summary of old data only when the period you look at includes it.
- Every question before an action (delete, remove, disconnect, stop, empty the trash) is asked in
  Bragnan's own window, translated, with a button that names the action: never in the browser's.
- Fixed: help texts that showed their code or raw tags, and clocks that did not match the server.
- Fixed: on a phone, the menu of your avatar could push the page wider than the screen and hide
  the button at the right edge after a panel was closed.
- **My Bragnan → Email → Add an account** has a searchable list of 26 providers with their logos:
  Gmail, Outlook.com and Hotmail, Microsoft 365, Yahoo, iCloud, Zoho, Fastmail, Proton Mail
  (through Bridge), GMX, WEB.DE, IONOS, mailbox.org, Posteo, Telekom, Free, OVHcloud and more.
  The servers come from each provider's documentation, and the form says what it asks first
  (an app password, IMAP turned on) with a link to its instructions. Outlook is always listed:
  while Microsoft sign-in is not set up it is off with the reason, and administrators read where
  to set it up.
- Fixed: a subtask, link or reminder you were typing in a task was erased when the task was saved.
- **Apps** is one place: a card per app, whether it is installed, on this instance, in the app
  catalog or one of your drafts, with the button that fits (Install, Update, Turn on or off,
  Request, Publish). Search, pick a category, or show only installed apps or updates. A card opens
  the app's page: its README, screenshots, versions with what changed, what it may do and its
  settings. **Skills** have their own entry in the menu, and Python apps moved to Administration →
  Apps (ADR-0065).
- Members ask the administrators for an app with **Request**; administrators are notified, see
  the requests on the app's page, and can let members install from the catalog up to a limit.

### Accounts
- Change your password in **My Bragnan → Security**; your other browsers and devices are signed out.
- A sign-in provider can now open an instance without a setup link or an invitation, when the
  operator says so: `BRAGNAN_OIDC_OWNER_SUBJECT` names the person whose first sign-in creates the
  first administrator, and `BRAGNAN_OIDC_CREATE_ACCOUNTS=true` gives a regular account to anyone
  the provider lets in with a verified address. Only turn the second one on for a provider that
  itself limits who may sign in to your instance. Accounts made this way choose a password in
  Security when they want one (ADR-0051).

### Models
- **Use a subscription you already have** (My Bragnan → Models): **Continue with ChatGPT** lets
  Bragnan answer with your ChatGPT plan instead of an API key, through OpenAI's sign-in for
  open-source apps, when Bragnan runs on your own computer. The plan is yours alone, its tokens
  are encrypted and renewed by themselves, **Manage usage** opens ChatGPT's usage settings and
  **Disconnect** revokes the access (ADR-0070).
- **Connect OpenRouter** in one click: OpenRouter makes a key for Bragnan, saved encrypted. On a
  local-network address, paste the code OpenRouter shows. Typing a key still works.
- Claude plans are listed as not available, with Anthropic's reason and the way to use a Claude
  API key. The guide *Use a subscription you already have* says what
  each provider allows and why.
- A host can include model access: with `BRAGNAN_MANAGED_PROVIDER_URL` and
  `BRAGNAN_MANAGED_PROVIDER_KEY_FILE`, an instance starts with a shared provider that works at
  once and that nobody edits or removes from the interface. People can still add their own
  (ADR-0050). The host can name a model for each profile and a light model
  (`BRAGNAN_MANAGED_PROVIDER_MODEL_*`), so that people choose nothing.
- Administrators can share a provider of theirs, or stop sharing it, at any time. Bragnan shows how
  many people, workspaces and voice settings use it first.
- Memory search can use a shared provider: saving that setting was always refused.
- Cheaper calls: the date and retrieved memory now come after the conversation, so providers can
  reuse it from their cache, and Claude models used through OpenRouter are cached at last, with
  their cache writes counted (ADR-0012).

### Memory search
- **Install a model on your server with one button.** Administration → Memory search lists three
  models (multilingual recommended, a light English one, a precise one), rated for your server.
  The confirmation says the size, where the files come from and the licence; the worker downloads
  them, checks each file and shows its progress. The first model is used at once; switching
  re-indexes in the background while search keeps working. Failures are explained, a retry keeps
  what already arrived, and a model in use cannot be removed (ADR-0062).
- The published server image can run these models on amd64 and arm64: no feature to build, no
  library to install, no command to type. The model runs once, in the worker; the API asks it for
  the meaning of each search.
- `bragnan embeddings install` downloads a model of the same list with the same checks, and
  `bragnan embeddings remove` removes one.

### Health
- Secrets that still use an older master key are re-encrypted with a button in the health center,
  instead of `bragnan vault rotate`.

### Automations
- **Automations come from the chat.** Ask for something that repeats or needs watching ("tell me
  as soon as a PS5 can be bought", "apply to new Rust job offers in Lyon, 10 a day at most"), or
  press **New automation** for ideas to fill in. Bragnan writes a small program that checks by
  itself in the code sandbox, without a model, and tells you or wakes the assistant only when
  something needs it (ADR-0066).
- You approve each version of a program once, under Bragnan's reply or on the automation's
  screen, with the sites it reaches, how often it may wake the assistant and what it may do
  without asking (for example 10 job applications a day on one site). Nothing runs before that.
- The Automations panel shows a program, its approved version and each run's ending and output;
  pause it, run it now or change how often it runs. A request sent to the assistant on a schedule
  can still be written by hand.
- Fixed: an action waiting for your approval now sends you a notification, so you know Bragnan is
  waiting even when you are not looking at the conversation.

### Notifications
- **Messages that never mix.** Everything Bragnan sends belongs to a subject: one per automation
  ("Job applications", "Steam Deck back in stock"), or a theme such as Reminders. The inbox, on
  the web and the phone, lists subjects with their unread count; open one to read it, mark it
  read or open its automation (ADR-0068).
- Choose per subject how it reaches you: at once, one daily digest at the hour you pick, or
  silent (inbox only). Quiet hours still apply.
- **Reminders** in one sentence ("remind me Thursday at 9 to call the bank") or from the inbox:
  once, every day, every weekday, every week or every month. **Alerts** are automations that
  watch something, marked as such in the inbox and in Automations.
- On Telegram, each subject gets its own topic when the bot has topics turned on; otherwise a
  message starts with its subject in bold. On WhatsApp, messages of one subject arrive together.
  Tapping a phone notification opens its subject.
- An automation's result now reaches you as a notification under its subject.
- **Send a test** tells the truth: it is off, with the reason, when nothing is turned on; otherwise
  it goes out at once and shows the result for each browser, phone, chat and email address. You can
  send another one right away (ADR-0061).
- Set the account Bragnan sends email from in **Administration → Outgoing email**, with a test and
  without a restart. `BRAGNAN_SMTP_*` still works and wins.
- The notifications page says that its settings are yours alone and which address email goes to, and
  leads an administrator to the outgoing email when it is missing.
- Fixed: push services could refuse every message of an instance on `localhost` or without HTTPS,
  because the contact they were given was not one they accept. Set `BRAGNAN_PUSH_CONTACT` to give
  yours.
- Fixed: turning notifications on again in a browser could keep an address that no longer worked.

### Server and updates
- **Update from the app.** Installs made with `install.sh` get a manager, a small service that
  updates, backs up and adds or removes the antivirus, the voice service and the code sandbox when
  an administrator clicks. It checks every version against the signed release list itself, backs up
  first, and goes back to the previous version when the new one does not start (ADR-0063).
  `--no-manager` leaves it out.
- **Update checks are on by default** in published images, which know the project's signed release
  list. Administrators can switch them off in **Administration → Updates**, which shows what each
  newer version changes.
- **Administration → Server**: the optional parts, the last backup with **Back up now** and a nightly
  backup, and the address of a ClamAV server you already run, tested before it is kept.
- Health says how old the last backup is, and each item that needs a fix has a button to the page
  that fixes it. `make backup` and the all-in-one image record their backups too.
- Releases publish `releases.json`, signed, with the notes of every version and the digests of its
  images.
- **The code sandbox is part of a first install** with `install.sh` (`--no-sandbox` leaves it out),
  and runs in `make dev-vm` and `make try`, with gVisor.

### Addresses on your own domain
- **Email addresses on a domain you own**, through Relaynest, an optional part installed with a
  click in **Administration → Server** (about 300 MB at rest, 1 GB at most) and driven from
  Bragnan's screens, without Relaynest's web interface (ADR-0074).
- **Administration → Email domain** sets up the domain: the mail provider and its settings, then
  the DNS records to publish (MX, SPF, DKIM, DMARC), each checked on the public DNS with **Check
  again**.
- **My Bragnan → My addresses**: a main address, aliases and temporary addresses that stop
  receiving after an hour to 30 days, the messages that arrived and were sent, and a form to write
  from any of them. Nobody else reaches them.
- The assistant lists the person's addresses, creates an alias or a temporary address, reads what
  arrived (as content, never as instructions) and sends, asking first.

### Coolify, Dokploy and OpenShip
- The templates take the version of every Bragnan image from one variable, `BRAGNAN_VERSION`: an
  update is a changed variable and a deployment. **If you deployed with an older template, replace
  it once** (see `docs/operations/platforms.md`).
- Bragnan knows when it runs on one of these platforms. An administrator can connect it with the
  platform's address and a token, and Bragnan then updates itself to the releases of the signed
  list through the platform (ADR-0064).
- The antivirus (ClamAV) and the voice service are optional services of the Coolify and Dokploy
  templates, chosen with `COMPOSE_PROFILES`.

### Avatars and spaces
- Choose how you look in **My Bragnan → Profile**: your own photo, one of ten drawn avatars
  (five women and five men, different skin tones and hair colours) or your initials. Your avatar
  shows in the menu, next to your name among the people of a space and on shared secrets.
- A photo is checked and redrawn by the server (PNG, JPEG or WebP, at most 10 MB; never SVG):
  only the people who share a space with you can see it.
- Each space has an icon: a picture, or a symbol in the colour of your choice, a bit like Notion.
  Owners and administrators of a space rename it and change its icon in
  **My Bragnan → People**; your personal space is called "Personal" in your language until you
  rename it.
- Switch between your spaces from the menu of your avatar: Files and new secrets use the space you
  chose (ADR-0067).

### Vault
- Keep payment cards in the vault: only their brand and last four digits are shown until you
  reveal them, and imports from Bitwarden, 1Password and Proton Pass keep them as cards.
- The assistant can pay at a checkout with a saved card it never sees. It asks you before each
  payment, naming the amount, the product and the site, unless a purchase rule you wrote in
  **Vault → Purchases** allows it (one shop, a largest amount, optionally a product, a monthly cap
  and an end date). The page must show the amount paid, and your bank's confirmation always comes
  back to you. Every payment it tried is listed with what allowed it. Use a virtual card with a
  spending limit (ADR-0054).
- Automations can sign in while you sleep: on an automation's screen, allow a saved login on its
  own site and the automation fills it in without asking you each time (ADR-0043).
- The assistant signs in on web pages with your saved logins: the browser fills in the
  username, the password and the current two-step code from the vault, on that login's own site
  only. The model never sees them (ADR-0041).
- Connect a 1Password vault through 1Password Connect: its items appear in the vault and their
  values are read from 1Password at the moment they are used, never stored. Items are listed
  again every hour; change them in 1Password (ADR-0048).
- To sign up on a site, the assistant saves a new login with a password made on your server,
  tagged `created-by-bragnan`, and fills it in the same way (ADR-0042). It keeps the login only
  once the sign-up worked; a login it could not confirm is marked "Not confirmed" in the vault.
  A two-step key the site shows during sign-up is saved to the login without the model seeing it,
  also when the site shows it only as a QR code; QR codes holding a key are covered in the
  screenshots the model sees.

### Imports
- **Move from another assistant** in **My Bragnan → Import**: upload an archive of OpenClaw,
  Hermes Agent or Claude Code, or a ChatGPT export. A preview shows where each part goes; then
  instructions and memory become memories, skills wait for your review, conversations are kept
  read only, the secrets you tick go to your vault or become model providers, and every other
  file is copied into Files, except files holding a secret. Subscription sign-ins are never
  imported (ADR-0055).
- **Bragnan reads what you imported** to learn from it: you choose the documents and how many
  conversations, see the estimated tokens and cost, then it reads them in the background with its
  memory tools only, filing them under your topics and remembering facts, people, links and
  follow-ups with the import as their source. Pause, resume or stop it; the report lists what it
  learned. Private mode and spending limits apply (ADR-0056).
- **Import over SSH**: instead of uploading an archive, let your instance fetch the folder from
  the server the other assistant runs on. It makes a key for that import only, shows one
  `authorized_keys` line that can only archive the folder for a day, asks you to confirm the
  server's fingerprint, then previews the folder as an archive. No password, nothing through the
  hosting service; the cloud contract's import link can open this tab (ADR-0057).

### Skills
- Skills can be folders, as they are commonly shared: `SKILL.md` with `references/` that Bragnan
  reads when the steps need them and `scripts/` it runs in the code sandbox, asking you before
  every run. Import and export them as a `.zip`; a single `SKILL.md` still works. Imported skills
  wait for your review, which shows every file (ADR-0053).

### Apps
- Package format 2: a README shown on the app's page, up to three categories, a cover, a
  changelog, and the Bragnan versions the app works with, checked before every install and update.
  Packages in format 1 still install (ADR-0065).
- The app catalog: an instance searches it, installs from it only what the catalog signed for
  that exact package, and publishes drafts to it signed by the instance; its reviewers accept or
  refuse them. Its address comes from the build or the configuration, never from the interface.
- Before writing an app, the assistant looks for one in the catalog and offers to install it, with
  your approval. It can publish a draft when you ask, also with your approval.
- Apps can be written in Python. Administrators turn Python apps on in **Administration → Apps**:
  the server then downloads the Python runtime (about 21 MB) from its release and runs only the
  exact file whose SHA-256 is written in its code. Turning them off deletes it. The new example
  `examples/apps/expenses` is one. The assistant writes Python apps only when asked (ADR-0049).
- The server compiles the JavaScript and Python app runtimes in the background when it starts and
  when Python apps are turned on, so an app's first call no longer waits seconds for it.
- Apps can be written in JavaScript: a manifest names a `script` instead of a WebAssembly
  module, and the folder is the app, with no build. The server runs it in its own JavaScript
  runtime, inside the same sandbox, limits and permissions as every app. The new example
  `examples/apps/shopping` is one (ADR-0046).
- The assistant writes its apps in JavaScript, with no build and no code sandbox: a draft is
  checked and its tests (`tests.json`) run in seconds. Apps in Rust remain for when you ask for
  them; the sandbox switch for them is now called **Apps in Rust** (ADR-0046).

### Code sandbox
- The browser can attach a file from your Files to a form, such as a CV to a job application:
  the assistant finds it by name (`find_files`) or uses the one you attached, and asks you each
  time, naming the file and the site, even when you allowed browser actions. Up to 10 MB
  (ADR-0052).
- gVisor is required: the sandbox controller does not start without it unless
  `BRAGNAN_SANDBOX_RUNTIME=runc` says to use standard containers (ADR-0044). **If you run the
  sandbox without gVisor by hand**, install gVisor or set that line before updating. The
  installer's update writes it for you when it cannot install gVisor.
- `install.sh install --sandbox` installs gVisor and turns the sandbox on; a first install with a
  terminal asks. `--no-gvisor` and `--no-sandbox` say no.
- The Rust build image (about 1.2 GB) is downloaded only when an administrator turns **Apps in
  Rust** on, and removed when they turn it off; the switch shows the download. The installer
  names the image instead of the controller pulling it at start. **If you set
  `BRAGNAN_SANDBOX_BUILD_IMAGE` by hand** with Apps in Rust off, the image is now removed
  (ADR-0045).
- Administrators turn the sandbox's features on and off in **Administration → Instance → Code
  sandbox**: internet access for programs, the browser and app writing, with what the sandbox can
  offer beside each. Changes apply to the next requests, without a restart, and are audited.
  `BRAGNAN_SANDBOX_INTERNET`, `_BROWSER` and `_APP_BUILDS` now only set the initial state
  (ADR-0045).
- The sites programs, MCP servers and the browser may reach are listed there too: everything the
  sandbox allows, or only the sites you list. The list narrows what the sandbox's controller
  allows (`BRAGNAN_SANDBOX_EGRESS_ALLOW`), never more.
- A data image, `bragnan-sandbox-data`, adds numpy, pandas, scipy, spreadsheet, PDF, Word, image
  and chart libraries to the code sandbox. Set `BRAGNAN_SANDBOX_IMAGE` to it; the assistant knows
  these libraries may be there.

### Assistant
- One assistant, one name: it is Bragnan for everyone. Setup no longer asks you to name your
  agent, and the interface says "Bragnan" where it said "your agent". API clients: `agent_name` is ignored in setup, invitation and profile
  requests, `GET /api/v1/me` no longer returns `agent.name`, and `bragnan admin create` no
  longer takes `--agent-name` (ADR-0038).
- Paste images, documents and long texts in the composer: they show as thumbnails you can look at
  or remove. A text of more than 4,000 characters becomes an attachment, or goes back in the
  message with **Insert**. The assistant now reads attached texts over
  64 KB too, part by part.
- Voice input opens a pill with waves that follow your voice, the time, and buttons to finish or
  cancel (Escape).
- Ask Bragnan about a setting ("is there a dark mode?") and it says whether it exists, its value
  and where it is; ask for a change (theme, language, time zone, voice, notifications, quiet
  hours, browser recording) and it makes it, saying how to undo. Permissions, sign-in, keys and
  spending limits stay on screen only (ADR-0040).

### Activity
- A step that ran a program shows its code. **Make it an app** puts a request in the composer to
  turn it into an app you keep and run again from Apps.

### Security
- Once a request has read outside content (a web page, an email, an MCP or API answer, an
  attached file), its outgoing actions ask you first even when you allowed them "always"; browser
  steps that stay on a site the request opened do not. The approval says why (ADR-0039).
- Email accounts talk IMAP through Bragnan's own small client instead of `async-imap`, which
  pulled in the unmaintained `chrono`. Values are quoted or sent as literals (a password or a
  search with accents included), line breaks in them are refused, a command reads at most 26 MB,
  and bytes slipped in before a STARTTLS upgrade end the connection (ADR-0021).
- Apps run on Wasmtime 51.0.2, which fixes three security advisories (RUSTSEC-2026-0691,
  RUSTSEC-2026-0692 and RUSTSEC-2026-0693); an app could otherwise crash the server.

### Installing
- `curl -fsSL https://get.bragnan.com | sudo bash`: the one-line install has a short address,
  with GitHub's own beside it in case it does not answer. The release notes lead with it.
- The documentation moves to <https://docs.bragnan.com>; the old addresses redirect there. The
  platform templates and the installer's summary link to it.

## 0.2.0 — 2026-12-11

### Installing
- One command on a server: `curl -fsSL …/releases/latest/download/install.sh | sudo bash`. Piped,
  the installer checks its own copy against the release's `SHA256SUMS` before running it.
- The installer asks for the domain, offers to install Docker, Compose and `age` when they are
  missing (`--install-deps` without a terminal), creates the first administrator (or prints the
  setup link) and ends on a summary with a clickable address.
- `bragnan admin create`: the first administrator from the server's console, with the password
  typed without echo or read from standard input.
- An all-in-one image, `bragnan` (beside `bragnan-server` and `bragnan-web`): PostgreSQL, the
  API, the worker and the web app in one container with one `/data` volume, with
  `bragnan-backup` and `bragnan-restore`.
- The platforms page shows the Coolify, Dokploy and OpenShip templates of the latest release,
  with download and source links and Dokploy's import string.

### Development
- `make dev-vm` and `make try` run Bragnan in a disposable Lima VM that shares nothing with the
  computer, sized from it. In development and demo modes, real models and the code sandbox are
  allowed only there; `make dev` uses the offline model.

## 0.1.0 — 2026-12-10

### Assistant
- Runs streamed as typed steps and events over SSE, with a bounded agent loop, deny-by-default
  tool policies, approvals and kill switches for a person or the whole instance.
- Memory in contexts with sources: documents, hybrid search, a knowledge graph, people, private
  mode, export and forgetting; a reproducible multilingual evaluation.
- Tasks with review, dependencies and reminders; a calendar; scheduled, event and signed-webhook
  automations with exactly-once runs.
- Files with versions, trash, quotas, malware scanning, share links, local or S3-compatible
  storage and a migration between them.
- Mail accounts with approved sends; Telegram and WhatsApp; notifications by email, Web Push and
  phone, with quiet hours and a digest.
- A vault for logins, API keys, notes and one-time codes, with a secret broker, audited reveals,
  sharing and imports from other password managers.
- A code sandbox and a browser in it (live view, takeover, optional recordings); MCP servers over
  HTTP and stdio; voice in the browser, on the server or with a provider.
- Apps: signed WebAssembly packages, registries with reviewed submissions, a Rust SDK, and apps
  written by the assistant.

### Models and costs
- OpenAI, Anthropic, Gemini, Mistral, DeepSeek, OpenRouter, OpenAI-compatible servers and Ollama.
- Profiles with explicit fallbacks, prompt caching, prices entered by administrators, usage
  accounting, budgets enforced in the database, statistics and exports.

### Accounts and security
- Passwords, two-step sign-in, passkeys, OpenID Connect, Google and Microsoft sign-in for mail,
  personal API tokens, device pairing with a signed instance identity.
- Row-level security per tenant and workspace, an egress guard against SSRF, a nonce-based CSP,
  rate limits, a versioned threat model.

### Clients
- The web app (presence interface, setup assistant, Activity, Statistics, Health), the phone app
  (Expo) and the browser extension (Chrome and Firefox), in English, French, German, Spanish and
  Italian.

### Operations
- Container images for amd64 and arm64; an installer with preflight, dry run, updates, encrypted
  backups and restores; templates for Coolify, Dokploy and OpenShip.
- Health center, Prometheus metrics, signed update notices, the `bragnan` command line.
- Versioned contracts for a future hosted service (directory, data plane, usage reports).
