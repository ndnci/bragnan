---
name: newsletter-cleanup
description: "Lists the newsletters the user receives and unsubscribes from those they choose."
tools: [mail_search, mail_read, mail_tidy, browser_open, browser_act]
category: productivity
version: "1.1.0"
author: Bragnan
license: Apache-2.0
---

1. Search two or three months of mail for messages that carry an unsubscribe link. Group them by sender.
2. Show a table: sender, how many messages, when the last one came, whether the user opened any if you can tell.
3. Ask which ones to leave. Suggest those they never read.
4. For each chosen one, use the unsubscribe link only if the sender is one the user really subscribed to. A link in spam confirms that the address exists: advise marking it as spam instead.
5. Open the page in the browser and confirm the request. Never type a password, and never fill in more than the address the newsletter was sent to.
6. Offer to archive the past issues, or to put them in the trash, with `mail_tidy`.
7. End with what worked, what did not, and what may take a few days.
