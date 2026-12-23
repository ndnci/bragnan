# ADR-0128: One sphere, and one message box, for the web and the phone

- Status: accepted
- Date: 2026-12-22

## Context

The phone app (ADR-0033) had screens of its own: a list of messages, and a field that only sent text. The web has the sphere,
the sky around it, the hologram (ADR-0126) and a message box with files, deep research, a model, limits and voice. Copying them would
make two versions that drift apart.

## Decision

**What draws the sphere is a package**, `packages/presence`: plain three.js, without React, the DOM or Expo. It holds the
shaders, the states, the sky, the marks of private requests, the turning by hand, the scenes of the hologram and where it stands.
The web gives it a canvas; the phone gives it `expo-gl`.

**The hologram's canvas is an interface** (`Ink`, in `hologram/pen.ts`) with the few drawing calls the scenes use. The web passes
a 2D canvas. The phone has none, so `hologram/glInk.ts` turns the same calls into triangles, drawn into a texture. Skia was ruled
out: a second drawing engine of several megabytes in the app, whose pictures would have to be copied into the sphere's at each frame.
Pictures (the browser's page, an image just made) are not drawn on the phone.

**What the message box decides is in `packages/client`**: which files may go with a message, what becomes of a long paste, which
models may be chosen, what a budget may be, when a silence ends a sentence, how an answer is cut to be read aloud. Each app
draws its own box and calls the same rules, with the same tests. Texts that both show are written once, in the web's
catalogs, and `shared:write` copies them for the phone.

**The buttons are in the same place on both**, in the same order: files, microphone, what the request is given (+), recent
requests, and at the other end the main action (send, add to the request, stop). People go from one to the other, and the hand
remembers where things are. A button added to one box is added to the other, at the same place.

**The steps of a request are worked out once**, in `packages/client` (`stages.ts`), with the subjects of the tools (`tools.ts`):
the phone and the web show the same steps, in the same state.

**The phone hears by itself.** With the `system` voice, the app uses the speech recognition of iOS or Android
(`expo-speech-recognition`), which may send what is said to Apple or Google: a window says so before the first use, as on the web
for browsers, with the instance's own voice as the other choice. Each member reads it once (`voice_settings.system_told_at`); the voice
settings say it too. This amends the Voice section of ADR-0033, where only the keyboard's microphone dictated. Where the module is missing, as in Expo Go,
the keyboard is still what dictates.

## Consequences

- A new scene, state or rule reaches both apps at once, and a change to `packages/presence` or `packages/client` has to be looked at in both.
- A scene may only use the calls of `Ink`. TypeScript refuses the others.
- Speech recognition cannot be tried in Expo Go: it needs a build of the app.
