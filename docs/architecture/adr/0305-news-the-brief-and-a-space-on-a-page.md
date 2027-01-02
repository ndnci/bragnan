# ADR-0305: The news, the morning brief and the conversation of a space on a page

Status: Accepted · Date: 2027-01-02 · Completes [ADR-0260](0260-pages-people-arrange.md), [ADR-0295](0295-sites-and-code-on-pages.md), [ADR-0159](0159-a-morning-brief.md), [ADR-0271](0271-working-together-in-a-space.md)

## Context
Three things people look at every day were not on a page: what the sites they follow published, what Bragnan told them in the morning, and what their family or their team says to Bragnan together. The last two exist, each on its own screen. The first needs the server to ask other
sites, at addresses that anyone can write.

## Decision
- **The server reads the news, never the device.** A feed (RSS or Atom) is asked for by the instance, through the guard of what leaves it (`bragnan_net`): a site learns neither who reads it nor from where. Its pictures are not shown, since they would be loaded from that site.
- **The address of a site is enough**: when it answers a page, the feed that this page names is read.
- **What is read belongs to everyone, and is asked for at most twice an hour**, kept in memory: ten screens open on ten pages are one request. A site that does not answer is left alone, longer each time.
- **Only words, dates and addresses are taken from a feed.** Nothing of it is drawn as HTML, and none of it is given to the assistant: what a site writes stays something to read.
- **A person agrees to the addresses.** An address that a steered model chose could carry a secret out, as for a [site in a frame](0295-sites-and-code-on-pages.md): what Bragnan put in the widget waits until somebody who can change the page looks at the addresses and presses
  **Read these sites**. When Bragnan changes them, it waits again.
- **The brief shows each person their own**, even on a shared page: the last one that was written, whatever became of the automation since, and when another comes. The widget writes nothing and costs nothing.
- **A conversation keeps the rights of its space.** The widget holds which space, and maybe which conversation; what is in it is asked for by whoever looks, with their own rights. Somebody who sees the page and is not in the space reads one sentence that says so. Nothing is marked as
  read because a page is open: opening a conversation or touching it does it.
- **News have a switch of their own** (`news`, on at first): it is the one part that asks something of other sites.

## Considered
- **Reading the feeds in the browser**: most sites forbid it, and it tells each of them who reads.
- **Keeping the articles in the database**, to search or to sum them up: an automation does it when somebody wants it. A page shows what there is now.
- **Writing a new brief from the widget**: each one is a request to a model. The button is where its cost is said, in My Bragnan.
