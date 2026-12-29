# The phone app

[`apps/mobile`](../../apps/mobile) is the Bragnan app for iOS and Android, built with Expo. It connects straight to
your instance: no account elsewhere, no relay for content. It has these screens:

- **Assistant.** Type or talk to the sphere; the reply streams in, with the approvals it asks for. A hologram and a few
  words under the sphere say what it is doing, with a button to pause it and to go on; a row of steps shows what is done
  and what it means to do next, and a touch on it opens them in full. The message box takes photos, pictures from the
  camera, files and long pastes, a deep research, a model and limits for the request, a dictation or a whole
  conversation by voice, and opens the recent requests again. Its buttons are where the web has them.
  Several requests go on at once: a pill above the message box opens their cards, one per topic.
  **Settings → Display** arranges this screen another way: as in a messaging app, with or without the sphere, or one answer
  per screen, where a finger goes from one to the next. The choice is the same as in the browser of a phone.
- **Inbox.** Approvals waiting for an answer, and notifications.
- **Tasks.** Add, tick off and reopen tasks.
- **Files.** Browse folders, open a file in another app, upload from the phone.
- **Memory.** Search what the assistant knows, and forget an item.
- **Your backups.** Back up everything you have, and go back to one of your [backups](../guide/backups.md).
- **Settings.** Paired instances, notifications on this phone, the voice mode.

Design: ADR-0033.

## Installing the app

**Android.** Each release has the app as a file:
[bragnan-android.apk](https://github.com/ndnci/bragnan/releases/latest/download/bragnan-android.apk). It comes a few minutes after the rest of the
release.

1. Open that link on the phone and download the file.
2. Open the file. Android asks whether your browser may install apps: allow it, once.
3. Open Bragnan, then [pair the phone](#pairing-a-phone) or try the demo.

To update, do the same with the next file: your instances and settings stay. The app does not look for a new version by itself. On the
[page of the releases](https://github.com/ndnci/bragnan/releases), **Watch → Custom → Releases** has GitHub tell you.

Turn notifications on in the app, in **Settings**. They come through Google: on a phone without its services, the app says that it
cannot receive them, your inbox still has everything, and your [chat apps](chat-apps.md) can notify you instead.

To check it before you install it, on a computer with the Android tools and the GitHub command:

```sh
gh attestation verify bragnan-android.apk --repo ndnci/bragnan
apksigner verify --print-certs bragnan-android.apk
```

The second one has to print `79a5777e044e03fdc6adea62e2f63a50f44075ba390b930ef477467d2c0ea79b`, the certificate of every version. Android itself refuses an
update signed by anybody else.

**iPhone.** Not on the App Store yet. Until then, open your instance in Safari and choose **Share → Add to Home Screen**.

## The demo

**Try the demo**, on the screen that pairs the phone, opens the app with fictional data, without a server or an
account. The requests it suggests are answered as they were when they were recorded, with their steps, hologram and
charts; any other gets an answer that says it is a demo. Its inbox has an action to allow or to refuse, and its files open,
can be changed and shared. Changes are kept in memory: they are gone once people leave. What needs a real instance (sending a file, notifications) says so.
**Report this answer** is the one thing that leaves the phone from the demo: it goes to the address of the build, as anywhere else.

**Leave the demo** is at the top of every screen, always at the same place, and in Settings. It goes back to the
instance of the phone, or to the screen that pairs one. An instance already paired is untouched, and closing the app
leaves the demo too.

It answers from the recording of the demo on the web (ADR-0047), which is not in the repository: `make mobile` and
`make mobile-android` fetch it the first time. Without a network, the app is the same, less the demo. Delete
`apps/mobile/assets/demo-data.json` to have the current one. Design: ADR-0129.

## Pairing a phone

1. In the web app, open **My Bragnan → Devices → Pair a device**, keep **Phone** and create the code.
2. In the app, scan the QR code, or paste the link, or type the address and the code.
3. The code and the link carry the fingerprint of the instance's key, and the app checks it by itself. When you type
   the address, the app shows the fingerprint: compare it with the one under the code, then confirm.

How pairing is protected:

- **Single use.** The code works once and expires after 10 minutes.
- **Instance check.** The app checks the instance's signed discovery document
  (`/.well-known/bragnan`) before it sends the code. From then on it pins the key.
- **A link is asked first.** A pairing link that opens the app, from a page, a message or the phone's own camera,
  connects nothing by itself: the app shows the address it leads to, and waits for the person to accept.
- **HTTPS only.** Release builds only talk to `https://` addresses. Development builds also accept
  `http://`, for test instances on a local network.
- **Several instances.** A phone can be paired with several instances. Switch between them in
  Settings.

**The instance moves.** Use a stable host name. If the instance answers at a new address and its
signed discovery names it, the app offers that address. It switches only once the person accepts.
If a server cannot prove it holds the pinned key, the app sends it nothing.

**Signing a phone out.** Sign a phone out from **Devices** in the web app, or with **Forget on this
phone** in the app. Either way its tokens stop working and it stops receiving notifications.

## What your assistant can ask your phone

When a request needs something that only your phone has, your assistant asks for it there, one thing at a time:

| It asks for | What is sent |
| --- | --- |
| Where you are | The position of the phone, rounded to about a kilometer unless the exact one is needed. The app says which. |
| A contact | The name, phone numbers, emails and addresses of the one you pick in your phone's list. |
| What your calendars hold | The title, time and place of the events of the days asked, 62 days at most. |
| An event to add | Nothing: your phone's own calendar opens with the event filled in, and you save it or not. |

The app shows what is asked and why. It reads nothing before you press the button, then shows all of what would be sent, and sends it
only when you press **Send**. Your phone asks for its own permission the first time. If you do not answer, the
request goes on without it: at once when you press **Do not answer**, after a day otherwise. Nothing is read while the app is closed.

From a computer, the question is shown too, and says to open the app. A phone has to be [paired](#pairing-a-phone).

To let the app see less, change its permissions in the phone's settings. An administrator turns it off for everyone in
**Administration → Features → Asking people's phones**, or with `BRAGNAN_FEATURE_YOUR_PHONE=off`.

## Health data

The app can send the person's own instance one line for each day of their health app ([Health data](../guide/health-data.md)). It reads Health on an iPhone and
Health Connect on Android, only while it is open, and only after the person turned it on and chose what may be read. Expo Go has neither: a built app is needed.

- **Android**: version 8 at least (`minSdkVersion` 26, set in `apps/mobile/app.config.ts`). The six permissions `android.permission.health.READ_*` are in the
  manifest. When Android asks why the app reads health data, the app opens on its screen about privacy (`WhyActivity`). Google Play asks for its health apps declaration before it takes a build that has them, also for a closed test.
- **iPhone**: the build has the HealthKit capability, which the identifier of the app needs in your Apple developer account. Apple reviews what
  the data is for.

To build an app without any of it, take the two plugins, the six permissions and `minSdkVersion` out of `app.config.ts`, and the packages out of `package.json`:
the screen then says that this app cannot read health data.

## On the home screen and on a watch

Keep a finger on an empty place of the home screen of your phone, choose **Widgets**, and look for Bragnan. There are two:

- **Ask Bragnan**: touch it to write, the camera to begin with a picture, the microphone to talk. It holds nothing of yours.
- **Today**: how many actions wait for your yes, and your tasks for today, the late ones with them.

They ask your instance nothing by themselves: **Today** shows what the app saw the last time it was open, and says when that was. It
shows numbers only, unless you turn on **Show the titles of my tasks** in **Settings → Widgets and watch**: anyone who sees your home
screen can then read them. The lock screen of an iPhone, which takes both, never shows a title.

A web page cannot start the microphone or the camera by imitating the link of a widget: such a link only opens the app.

**On an Apple Watch** (experimental), ask by voice, by the keyboard or by drawing letters, then read the answer or have it read aloud. What you
ask next goes on with the same subject. An action that needs your yes is answered on your phone.

1. Add Bragnan to your watch from the **Watch** app of your iPhone.
2. In the Bragnan app of your phone, open **Settings → Widgets and watch → Connect my watch**.
3. Open Bragnan on your watch and wait a few seconds.

The phone gives the watch a code that works once, and the watch gets a session of its own: it then talks to your instance by itself, over the
phone, Wi-Fi or a mobile network, and needs an address that it can reach from there. It is in your list of devices, where you can sign it out.
Forgetting the instance on the phone signs the watch out too, the next time it hears from the phone.

An administrator turns all of it off in **Administration → Features → Phone widgets and watch**, or with `BRAGNAN_FEATURE_PHONE_WIDGETS=off`.
Widgets are emptied the next time the app opens. Expo Go has neither: a built app is needed.

To build it for an iPhone, set your team in `BRAGNAN_APPLE_TEAM_ID`. The app has two more identifiers of its own, for its widgets (`.widgets`) and its watch
(`.watchkitapp`), and the [app group](https://developer.apple.com/documentation/xcode/configuring-app-groups) that it shares with its widgets.

## Sharing with Bragnan from another app

In any app of your phone, choose **Share**, then **Bragnan**: a link, a text, pictures or files, up to ten at once on an iPhone. They wait in the
message, where you write what you want done with them. Nothing is sent before you send the message.

On an iPhone, the app that you build needs an [app group](https://developer.apple.com/documentation/xcode/configuring-app-groups) of its own:
`expo-sharing` names it after the identifier of the app.

## Notifications on phones

Phones get notifications through Expo's push service, which hands them to Apple or Google. This is
off until an administrator turns it on, in **Administration → Chat apps and phones**. It can also be
set in the environment of **both the API and the worker**, which wins over the app
([Settings](settings.md)):

| Variable | Meaning |
| --- | --- |
| `BRAGNAN_MOBILE_PUSH` | `off` (default) or `expo`. |
| `BRAGNAN_MOBILE_PUSH_URL` | Push endpoint. Defaults to Expo's (`https://exp.host/--/api/v2/push/send`). Must be `https://`. |
| `BRAGNAN_EXPO_ACCESS_TOKEN_FILE` | File holding an Expo access token, only when the app's Expo project requires one ("enhanced push security"). `BRAGNAN_EXPO_ACCESS_TOKEN` also works. |

**What a push contains.** A push says only that something happened. The text is a generic line in
the person's language, "You have a new notification.". The data is the instance id, the
notification id and its subject's id. The title, body, sender and subject name never leave the
instance. When the person taps the push, the app opens that subject of the inbox and reads its
messages from the instance with its own token.

The usual notification rules apply to pushes: per-channel settings, quiet hours, digests,
each subject's choice (at once, daily digest or silent) and priorities. Phones count as the **Push** channel, together with browsers.

**Tokens.** A push token belongs to the phone's session:

- It is deleted when that session is signed out, revoked or expires.
- It is deleted when the person turns notifications off in the app.
- It is deleted when Expo reports it unknown.

**Network.** The worker must reach the push endpoint over HTTPS. Requests go through the egress
guard.

## Running it on your computer

For contributors. Run `make dev` in one terminal, then one of these in another:

| Command | What it does |
| --- | --- |
| `make mobile-android` | Opens the app in an Android emulator. The first time, it asks before it installs the emulator and its tools in `~/Android/Sdk` (about 6 GB). |
| `make mobile` | Shows a code to scan with your own phone, iPhone or Android, with Expo Go installed on it. Needs none of the Android tools. |
| `make mobile-stop` | Stops the emulator. What it holds is kept. |

A change to the code shows in the app at once. `make doctor` says what is installed.

**Pairing.** In the web app, open **My Bragnan → Devices → Pair a device** and choose **Phone**. In
the emulator, copy the link into the app: the emulator's `localhost` is your computer. A phone scans
the code, but it cannot open `localhost`. Set `BRAGNAN_PUBLIC_URL=http://<your computer's address>:3000`
in `.env` and start `make dev` again: `make mobile` tells you the address, and whether the instance
announces it. The phone and the computer must be on the same network, with ports 3000 and 8081 open.

**What Expo Go cannot show.** Notifications and the phone's own speech recognition need a build of the app
([Building the app](#building-the-app)). In Expo Go, choose the instance's voice to talk, or dictate with the keyboard.
Expo Go also lays the screens out by the phone's own language: to see Arabic from right to left, set
the phone to Arabic, not only the account.

**Which systems.** The Android tools install themselves on Linux (x86_64) with virtualization (KVM).
Elsewhere, install Android Studio and create an emulator named `bragnan-30`. The iPhone simulator
exists only on macOS; from Linux, an iPhone runs the app with Expo Go.

**Memory.** The emulator goes through the guard of heavy commands, like everything else: it waits
for enough free memory, and is stopped before your computer runs short.

### Moving to a new Expo release

The app's packages are compiled together, so they move in one change. Dependabot leaves them
alone. Wait until the release is stable and Expo Go for it is on the App Store, then change every
version of `apps/mobile/package.json` to what `expo/bundledNativeModules.json` of that release
lists. The test of `apps/mobile` refuses a mix. From release 59 on, take the rules for `expo-gl` out of
`apps/mobile/app.config.ts`: it has them itself.

## Building the app

Push tokens come from an Expo project, so the build needs one:

| Build variable | Meaning |
| --- | --- |
| `BRAGNAN_EAS_PROJECT_ID` | The Expo (EAS) project id. Without it the app still works, but it cannot receive notifications and says so in Settings. |
| `BRAGNAN_GOOGLE_SERVICES_FILE` | The path of the `google-services.json` of a [Firebase](https://console.firebase.google.com/) project that has an Android app with the same identifier. Without it an Android app cannot receive notifications. Not needed for an iPhone. |
| `BRAGNAN_PRIVACY_POLICY_URL` | The privacy policy that the app opens, in **Settings** and on **Health data**. The official app has its own; a build with another `BRAGNAN_APP_ID` shows none until you give one, and both stores ask for it. |
| `BRAGNAN_ANSWER_REPORTS_URL` | Where **Report this answer** sends an offensive answer: an HTTPS address that takes the JSON of ADR-0248. The official app has its own; a build with another `BRAGNAN_APP_ID` shows no such button until you give one, and both stores ask for a way to report. |
| `BRAGNAN_APP_ID` | iOS bundle id and Android package. Defaults to `com.bragnan.app`, the one of the official app; use your own for a build of your own. |

Commands:

```sh
pnpm --filter @bragnan/mobile start       # development server (Expo Go or a development build)
pnpm --filter @bragnan/mobile typecheck
pnpm --filter @bragnan/client test        # pairing, token refresh and streaming logic (shared)
pnpm --filter @bragnan/mobile recording   # what the demo answers from, when it is not there yet
npx expo export --platform android        # from apps/mobile: checks that the bundle builds
```

Store builds use EAS Build, with the profiles of `apps/mobile/eas.json` and your own Expo, Apple and Google
accounts: [Publishing the phone app](mobile-publishing.md) goes through it. A build you give to others under another
name and icon has its own `BRAGNAN_APP_ID` too ([trademark policy](../../TRADEMARKS.md)).

A pull request that changes the app compiles it for both systems (`.github/workflows/mobile.yml`), opens the Android
build in an emulator and enters its demo. `scripts/mobile.sh try path/to/app.apk` does the same here. The build can be
downloaded from the run, to try it on a phone.

## Voice

The app follows the person's voice setting:

- **This phone's speech.** The phone's speech recognition writes what is said, and its own voice reads
  the answers. Recognition may send the voice to Apple or Google: the app says so before the first use.
- **Your instance's voice, or a provider.** The app records, sends the recording (`audio/mp4`) to the
  instance to be transcribed, and plays the speech the instance returns.

The microphone of the message box dictates. **Talk with Bragnan**, or a touch on the sphere, starts a conversation:
a silence sends what was said, and the answer is read aloud.

**Your phrase** ([voice.md](voice.md#a-phrase-that-wakes-bragnan)) works here too: choose it, or turn it on for this phone,
in **Settings**. The phone listens while the app is on its screen, and stops when it goes behind or the phone locks. The
home screen shows it and pauses it. The app opens a page of your instance, `/wake/phone.html`, which nobody sees: a proxy in
front of the instance has to let it through.

Recordings are deleted from the phone after sending. The instance does not store them
([voice.md](voice.md)).

## Troubleshooting

| Symptom | Check |
| --- | --- |
| "The server cannot prove it is the instance that made this code" | The address reaches another server (a proxy, a captive portal, a wrong host). Nothing was sent to it. |
| "The address must start with https://" | Put the instance behind TLS, or use a development build on a test network. |
| Settings says the instance does not send notifications to phones | `BRAGNAN_MOBILE_PUSH=expo` is not set on the API. |
| "This build of the app cannot receive notifications" | The app was built without `BRAGNAN_EAS_PROJECT_ID`, or for Android without `BRAGNAN_GOOGLE_SERVICES_FILE`. |
| Your phrase: "What shows web pages on this phone is too old" | The app listens with the phone's own web engine: Android System WebView 91 or later (updated in the Play Store, apart from Android), or iOS 16.4 or later. |
| Notifications stop after a while | The phone's session expired (`BRAGNAN_DEVICE_TTL_DAYS`) or was signed out. Pair it again. |
