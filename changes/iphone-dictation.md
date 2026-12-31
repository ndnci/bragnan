### Bragnan on your phone, from the browser
- **Fixed:** on iPhones and iPads since iOS 27, dictation worked once, then stayed on "Waiting for the microphone". The recognition of the device has a fault.
  When your server has the voice service, Bragnan now listens by itself on these devices. Without it, the message says what to do.
  ([Voice](https://docs.bragnan.com/operations/voice))
- **Fixed:** with the voice service of your server, a dictation of more than half a minute could end in an error, and everything you had said was
  lost. A long dictation is now sent in pieces and written down while you speak. A piece that fails is sent again by itself, in smaller parts, and
  if the server still does not answer, the recording is kept on your device with **Try again**.
- **Fixed:** the sphere could be missing from the home screen when you came back to the app. It is drawn again.

  <picture><source media="(prefers-color-scheme: dark)" srcset="https://github.com/user-attachments/assets/efa406a9-7bf6-4c3e-aec3-2a598284a16e"><img src="https://github.com/user-attachments/assets/1bb2d2c7-0f5c-4e1a-8ff9-a5899a424f61" alt="What you said is kept when the server does not answer, with a button to try again" width="720"></picture>
