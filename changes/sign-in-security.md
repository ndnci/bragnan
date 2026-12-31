### Sign-in security
- **A page for it**, in Administration, Members: how many wrong passwords are accepted and how long the wait is, who is held back now with a button to let them in, and how
  many accounts have a second step.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/4ce58e45-44ad-4c7a-a4d1-3c519d2bb0b2"><img src="https://github.com/user-attachments/assets/b5a03dac-90df-4992-8ad5-e7bce74edebd" alt="Administration, Members: how the sign-in is protected, and who is held back now" width="720"></picture>

- **A check against robots**, off by default. Bragnan's own asks nobody outside and there is nothing to click. Cloudflare Turnstile, hCaptcha, Google reCAPTCHA and
  Friendly Captcha are there too. A service is saved only once it worked in front of you, and Bragnan's own replaces it while it does not answer.
  ([Sign-in security](https://github.com/ndnci/bragnan/blob/main/docs/operations/sign-in-security.md))

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/677b462a-4393-4b69-911a-271fd4fcf1ad"><img src="https://github.com/user-attachments/assets/ee5b12f0-5a02-4561-9109-8d937ac56eb3" alt="The checks against robots to choose from" width="720"></picture>

- **Nobody can keep you out any more by typing your email**: a browser that signed in before is counted apart from strangers. For the others, each wait is twice as long as the one before.
- The sign-in page says how many minutes are left before the next try.
- **The activity log says every action in words**: 29 of them, such as taking control of the browser or sending an email, were only "Another action".
