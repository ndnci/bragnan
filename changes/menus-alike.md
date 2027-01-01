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
