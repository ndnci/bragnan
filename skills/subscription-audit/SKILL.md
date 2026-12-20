---
name: subscription-audit
description: "Finds what the user pays every month or every year and what they could stop."
tools: [mail_search, mail_read, create_task, create_reminder]
category: finance
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Search a year of mail for receipts, renewals, trials and invoices. A statement given as a text or CSV file helps: ask for it.
2. Make a table: service, price, how often, next payment, when it was last used if you can tell. Give the total for a year.
3. Mark the ones that look unused, those that do the same thing, prices that went up and trials about to become paid.
4. For each one to stop: how to do it, by when, and what is lost.
5. Offer the tasks and the reminders. Cancel nothing without an explicit yes.
