# ADR-0307: A text on a page that Bragnan keeps up to date

Status: Accepted · Date: 2027-01-02 · Completes [ADR-0260](0260-pages-people-arrange.md), [ADR-0305](0305-news-the-brief-and-a-space-on-a-page.md)

## Context
An answer can already be put on a page, and stays as it was written. People want the same text a day later with what changed since. An automation can write it, but its answer goes to the inbox with a notification, and nothing of it is on the page. A text that writes itself
again also costs money each time, whether or not somebody reads it.

## Decision
- **Each text is an automation**, with a purpose of its own, `page`. The scheduler, the limits of tries, the history, the permissions of a run without its person, the budget of a month: all of it exists and is not made twice. The widget, `written`, holds the identifier of the automation
  and nothing else.
- **There is always a cap for the month.** It is asked in the form with a small amount in it, in the terminal and by the assistant too. A text without one is refused by the server.
- **A short list of rhythms**: every 1, 2, 3, 6 or 12 hours, or at a time on some days. Not every few minutes: each text is a request to a model.
- **Nothing is written for nobody.** Reading the widget on a screen that is in front of somebody says that they looked. After three texts that nobody looked at, the automation has no next time; when its owner looks again, a new text is written at once and the rhythm goes on. One that no
  page shows any more is paused.
- **No notification.** The text is where it was asked for. A pause after failures, or a cap that is spent, is said in the widget and, as for every automation, to its owner.
- **Changed from its page.** The editor of automations and the assistant refuse to change what is asked in one, and say which page it is on. Pausing, running and deleting it stay in the automations.
- **Its owner alone reads it**, as the morning brief: it may come from their mail or their files. Whoever else sees a shared page reads one sentence.
- **Another automation can be shown** by the same widget: what it last answered. It keeps its own rhythm, its messages, and never sleeps because of the page.
- **A switch for the instance**, `kept_texts`, on by default: what it costs is bounded by each person's caps and by the budgets that exist.

## Considered
- **Writing when the page is opened**, if the text is old: nothing is spent for nobody, but the person waits for a text that they came to read. Coming back after a long time still does this.
- **Updating the text by parts**, from what changed: models rewrite a whole text more reliably than they patch one, and the last text is not given to the next run as if it were true.
- **Showing it to the people a page is shared with**: a choice that would have to be made for each text, knowing what it will say later. It can be added as an explicit choice.
