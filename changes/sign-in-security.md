### Sign-in security
- **A page for it**, in Administration, Members: how many wrong passwords are accepted and how long the wait is, who is held back now with a button to let them in, and how
  many accounts have a second step.
- **A check against robots**, off by default. Bragnan's own asks nobody outside and there is nothing to click. Cloudflare Turnstile, hCaptcha, Google reCAPTCHA and
  Friendly Captcha are there too. A service is saved only once it worked in front of you, and Bragnan's own replaces it while it does not answer.
  ([Sign-in security](https://github.com/ndnci/bragnan/blob/main/docs/operations/sign-in-security.md))
- **Nobody can keep you out any more by typing your email**: a browser that signed in before is counted apart from strangers. For the others, each wait is twice as long as the one before.
- The sign-in page says how many minutes are left before the next try.
- **The activity log says every action in words**: 29 of them, such as taking control of the browser or sending an email, were only "Another action".
