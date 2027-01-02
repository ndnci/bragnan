# Tables

A table is a list with the columns you choose: the job offers you answered, your prospects, the products whose stock you watch, your
expenses. You fill it, your assistant fills it, and your automations fill it while you do something else.

## Make one

Open **Tables** in the menu, then **New table**:

- **Ask Bragnan to make it**: say what you want to follow, in your own words. Your assistant chooses the columns, makes the table, and
  can put in it what it already knows.
- **Start from a model**: job applications, prospects, stock to watch, expenses, contacts, books and films.
- **An empty table**, whose columns you add one by one with **+** at the end of the headers.

If you share a space with others, choose it when you make the table: they will see it, and those who can write in the space can fill it.

## Bring one you already have

**Import a file**, beside **New table**, makes a table from a CSV or TSV file, an Excel file (`.xlsx`), or the `.zip` of a Notion export.
Airtable and Google Sheets give a CSV. A file can have 20 MB and 50,000 rows.

1. **Choose the file.** Bragnan reads it and guesses what each column holds. Nothing is made yet.
2. **Look at the columns**: change a name or what it holds, and untick what you do not need. When dates can be read in two ways (03/04),
   say which one is right.
3. **Import.** The rows are written in the background: you can close the window and do something else.

At the end, the table says how many rows were added, and shows what could not be kept, line by line: one wrong line never loses a file.

To add rows to a table you already have, use **Import rows from a file** in its menu. Each column of the file goes into the one with the same
name, or into the one you choose. **Compare by** a column, and the rows that are already there are updated instead of being added again.

## Copying from a connected service

Leaving Notion, Airtable or another service that has an API? [Connect it](apis.md), then ask: “Copy my Projects base from Notion into a table.”
Bragnan looks at one page, makes the table, and tries on the first rows. Then the server copies everything in the background, without your
model: a long list costs nothing more.

- **You see where it is** above the rows, on the web, on your phone, and with `bragnan tables copies` in a terminal: its steps, the rows so
  far, and why it waits when it does.
- **It is gentle with the service.** It asks for one page at a time, slows down when it is told to, and waits until the hour the service gives.
- **An error starts nothing again.** It tries again by itself for a few hours. If it still cannot go on, you are told why, once, and it stays at
  the last row that was copied: **Go on** starts from there, and **Ask Bragnan to look** has it repaired. No row is added twice.
- **It copies once.** What changes in the other service afterwards does not come, and nothing is ever changed there. Files, comments and links
  between bases do not come: a cell gets their text or their address.

## Columns

| It holds | Good to know |
| --- | --- |
| Text, long text, web address, email address, phone number | An address opens, a number is called from a phone |
| Number, amount | With a unit or a currency; their sum is under the table |
| Computed | Worked out from the others: `price * quantity`, `round(total * 1.2, 2)` |
| Choice, tags | Each choice has a colour; add one from the list itself |
| Box to tick, date, date and time | |
| Person, file, task | Someone of the space, one of your files, one of your tasks |
| Row of a table | Links two tables: a contact and their company |

Two settings of a column are worth knowing:

- **Required**: no row is kept without it.
- **Once only**: two rows never have the same value. With it on the link of an offer, an automation that looks every morning never adds the
  same offer twice.

You can change what a column holds later. What cannot follow (a word in a column that becomes a number) is emptied only if you say yes.

## Look at it

Click a cell to change it, and a header to sort. **Filter** keeps the rows that match your conditions, **Group by** puts them under their
state, **Columns** hides those you do not need. **How the rows are shown** makes cards, a calendar or a chart of them. **Keep as a view** gives a name to all this: “To follow up this week” is then one click away.
Dates can be said from today, so a view stays right tomorrow.

Tick several rows to change or delete them together. Open a row to see all its columns, the rows that name it, and **what happened** to it:
who changed what, you or your assistant, and in which request. **Create a task** makes a task linked to the row.

On a phone, each row is a card. The phone app has your tables too, under **More**: find rows by words or by their state, add one, change it.
In a terminal, `bragnan tables` does the same ([the terminal](terminal.md)).

## Ask, and automate

Your assistant looks in your tables when a question is about them, and counts without guessing:

> How many applications did I send this month, and how many are waiting for an answer?

> Add the offer I just showed you to my applications, as sent today.

An automation can do it by itself:

> Every morning, look for front-end jobs in Lyon, and add the new ones to my table “Job applications”.

A table can also start an automation. In **Automations**, choose **On an event**, then:

- **When a row is added to a table**;
- **When a column of a table takes a value**: a choice, a tag, or a box that is ticked or unticked.

> When an application becomes “Interview”, create a task to prepare it, due in two days.

In the title and the text of the task or of the notification, the name of a column in braces becomes what the row says there:
`Prepare {Company}` gives “Prepare Acme”. When the automation asks Bragnan something instead, Bragnan gets the whole row.

A row that an automation wrote starts no other one, so nothing ever goes round in circles. The rows of a file you import start nothing either.

It adds and changes rows without asking you, as it does for your tasks; it always asks before it deletes any, or a column,
a view or the whole table. You can change this in **My Bragnan → Permissions**.

## Take it elsewhere

**Export as CSV**, in the menu of the table, gives the rows on screen, with your filters, for any spreadsheet. A table you no longer use can
be **put away**: it is kept, and **Show the tables put away** brings it back. Deleting a table is for good.

An administrator can turn tables off for everyone in **Administration → Features**. Nothing is deleted.
