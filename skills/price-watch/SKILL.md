---
name: price-watch
description: "Watches a price or a stock and tells the user when it is worth it."
tools: [browser_open, browser_read, create_automation_script, test_automation_script]
category: shopping
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Get the page of the product, the price that would make them buy, and until when to watch.
2. Open the page and find where the price is. Check that it is the total price, with delivery if the user wants it.
3. Write a small program that reads this price a few times a day and alerts only when it goes under the limit or comes back in stock. It keeps the last price, so the same alert is not sent twice.
4. Make it say clearly when it can no longer read the page, rather than stay silent.
5. Test it, show the price it read, and ask the user to approve it.

Once a day is enough for most things. Do not buy anything.
