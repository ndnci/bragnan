---
name: expense-report
description: "Gathers the expenses of a trip or a month into a table that is ready to send."
tools: [mail_search, mail_read, find_files, read_file, run_code]
category: finance
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Ask for the period, the purpose, the currency and the rules of the employer or client if there are any.
2. Find the receipts in the mail and in the files. List those you could not open.
3. For each: date, shop, category, amount, tax when shown, currency, and the rate used with its date.
4. Compute the totals with `run_code`, never in your head. Give them by category and overall.
5. Produce a CSV or a spreadsheet file, and a short text that goes with it.
6. Show what is missing or looks counted twice.
