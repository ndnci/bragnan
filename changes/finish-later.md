### Automations
- **An automation finishes its work at a better time**: it can write a message at two in the morning and send it at nine, by itself, with the permissions
  that it already has. What waits is in its history and in the calendar, with what is left to do, and you start it now or cancel it. In a terminal:
  `bragnan automations later`. ([Finishing later](https://github.com/ndnci/bragnan/blob/main/docs/operations/automations.md#finishing-later))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4a752de1-60b9-429a-8cde-2851a9afb0f8"><img src="https://github.com/user-attachments/assets/ede101c9-7b18-4d61-a59f-517708e8c3a8" alt="The history of an automation: what waits for its time, with what is left to do" width="720"></picture>
- **What an automation finds is never lost**: when it finds something after its last wake of the day, while Bragnan is busy, or once the budget of the month
  is spent, Bragnan works on it as soon as it can, instead of forgetting it. **Retry** after a failure works on the same finding too.
