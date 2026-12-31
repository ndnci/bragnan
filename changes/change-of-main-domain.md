### A new address, without losing anything

- **When you change the main domain, Bragnan lists everything that knows the old one**: Google, Microsoft, your chat apps, your webhooks, your passkeys… with the
  exact address to give each service, and a button to copy it. ([Domains](https://github.com/ndnci/bragnan/blob/main/docs/operations/domains.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/c57697ee-680f-416e-b675-c3e0dcadc07f"><img src="https://github.com/user-attachments/assets/97c8e6b5-a505-41dd-a2a2-9f3f7c95bfb7" alt="After a change of main domain: what still knows the old address, with the new one to copy" width="720"></picture>

- **The old domain goes on working** for the services and the devices that call it. Until now, what they sent there was lost. Bragnan shows which ones still use it.
- **Bragnan does what it can by itself**: GitHub, Telegram, Viber and Zalo get the new address, and your computers follow it.
