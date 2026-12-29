# Publishing the phone app

How a build of [`apps/mobile`](mobile.md) gets to the App Store, to Google Play and to a file people download. For the
maintainers of the official app, and for anyone who publishes a build of their own under another name
([trademark policy](../../TRADEMARKS.md)). Design: ADR-0129.

A person starts every build for a store and every submission. Only the [file to download](#a-file-to-download) is made by itself, with each release.

The rules of the stores were read on 2026-12-23. Each has its link: read it again before you rely on it.

## Accounts

| Account | Cost | What to know |
| --- | --- | --- |
| [Apple Developer Program](https://developer.apple.com/programs/enroll/) | 99 USD a year | As an individual, your legal name is shown as the seller. An organization needs a D-U-N-S number. |
| [Google Play Console](https://support.google.com/googleplay/android-developer/answer/6112435) | 25 USD, once | A personal account made since November 2023 first runs [a closed test](https://support.google.com/googleplay/android-developer/answer/14151465): at least 12 testers, opted in for 14 days in a row. |
| [Expo](https://expo.dev/signup) | None to start | Builds the app on its own computers, iOS included: no Mac is needed. Holds the signing keys. |

**In the European Union**, a seller who is a "trader" shows an address, a phone number and an email on the page of the app
([Apple](https://developer.apple.com/help/app-store-connect/manage-compliance-information/manage-european-union-digital-services-act-trader-requirements/)).
Choose them before you enroll: they are public.

## Once

From `apps/mobile`, with [EAS CLI](https://docs.expo.dev/eas/) installed and signed in (`eas login`):

1. Create the Expo project with `eas init`, and keep its id. The configuration of this app is a program, so the command cannot
   write in it: the id goes into the variable `BRAGNAN_EAS_PROJECT_ID`.
2. Give the same variable to the builds, for the environments `preview` and `production` of the Expo project
   ([environment variables](https://docs.expo.dev/eas/environment-variables/)). A build of your own also sets `BRAGNAN_APP_ID`.
   **The identifier can never change once the app is published.**
3. Create the app in App Store Connect and in the Play Console, with the same identifier. The name of an app is unique in
   the App Store: this is what reserves it.
   The iPhone app holds two others, with identifiers of their own: its widgets (`.widgets` after that of the app) and the app of the watch
   (`.watchkitapp`). EAS makes them, and the app group they share, the first time it signs. Set `BRAGNAN_APPLE_TEAM_ID`.
4. For notifications, let EAS create the key of Apple (`eas credentials`), and give it the one of Firebase for Android
   ([Expo's guide](https://docs.expo.dev/push-notifications/push-notifications-setup/)).

Keys and service accounts stay with Expo or on your computer, never in the repository.

## A build

`apps/mobile/eas.json` has two profiles:

| Profile | What it makes |
| --- | --- |
| `preview` | An APK to install on any Android phone, and an iOS build for the iPhones registered with your Apple account. |
| `production` | What the stores take. The version is the one of the repository, and the build number comes from it. A second build of the same version sets `BRAGNAN_APP_BUILD`, from 1 to 9: a store refuses the same number twice. |

```sh
export BRAGNAN_EAS_PROJECT_ID=…
eas build --profile preview --platform android
eas build --profile production --platform all
```

Every build first fetches the recording of [the demo](mobile.md#the-demo), and stops without it: the reviewers of the
stores need it.

**Try it on a phone before you submit it.** Notifications and the phone's own speech recognition cannot be seen in Expo Go.

## Submitting

```sh
eas submit --profile production --platform ios       # to App Store Connect: TestFlight first
eas submit --profile production --platform android   # to the internal test of Google Play
```

Neither puts the app in front of the public: that is a button in App Store Connect and in the Play Console. Google Play
may refuse the first upload of a new app this way: do that one by hand in the console
([Expo's guide](https://docs.expo.dev/submit/android/)).

### What each store asks

| | App Store | Google Play |
| --- | --- | --- |
| Pictures | [iPhone only](https://developer.apple.com/help/app-store-connect/reference/app-information/screenshot-specifications/): the app does not say that it supports the iPad | [At least two](https://support.google.com/googleplay/android-developer/answer/9866151), an icon of 512 × 512 and a banner of 1024 × 500 |
| Privacy | The address of a privacy policy, and the "App Privacy" answers | The address of a privacy policy, and the "Data safety" answers |
| Encryption | Nothing at each upload: the app says that it only uses HTTPS and signatures (`ITSAppUsesNonExemptEncryption`) | |

Take the pictures in the demo: its data is fictional.

**Privacy answers.** The app sends what people write, say and attach to **their own** instance, and nothing to the makers of
Bragnan: no analytics, no advertising, no crash report. Two things go elsewhere, and only when people turn them on: a push
token goes to Expo, then to Apple or Google ([notifications](mobile.md#notifications-on-phones)), and speech recognition
of the phone may send the voice to Apple or Google ([voice](mobile.md#voice)).

### What to tell the reviewers

They have no instance, and a pairing code cannot be given to them. Apple accepts a built-in demo
[with its approval](https://developer.apple.com/app-store/review/guidelines/#app-completeness), so ask for it in **App Review
Information → Notes**. Google asks how to get in under
[**App access**](https://support.google.com/googleplay/android-developer/answer/9859455). The same text does for both:

> Bragnan is a client for a server that people host themselves, so there is no account of ours to sign in with. The app has a
> built-in demo that needs no server and no account: on the first screen, touch "Try the demo". Every screen then opens with
> fictional data. Touch one of the requests under "Try asking" on the first tab to see an answer. "Leave the demo", at the top of every
> screen, goes back. We ask you to accept this demo mode instead of a demo account.

## A file to download

Each release makes `bragnan-android.apk` by itself (`release.yml`, ADR-0246): built, signed, tried in an emulator, then added to the release with its
SHA-256 and its attestation. To try that before a release, run the workflow **Phone app** by hand with **Sign the Android app**: the signed file is
in the run, and nothing is published.

It needs two secrets of the repository:

| Secret | What it holds |
| --- | --- |
| `BRAGNAN_ANDROID_KEYSTORE` | The key, a PKCS #12 file in Base64, under the name `bragnan` |
| `BRAGNAN_ANDROID_KEYSTORE_PASSWORD` | Its password |

For notifications it also needs these two. Without them the app works, and says that it cannot receive notifications:

| Name | What it holds |
| --- | --- |
| `BRAGNAN_GOOGLE_SERVICES`, a secret | The content of the `google-services.json` of the Firebase project |
| `BRAGNAN_EAS_PROJECT_ID`, a variable | The identifier of the Expo project |

The key that sends the notifications (FCM V1) stays with Expo: never give it to GitHub.

`apps/mobile/android-certificate.sha256` has the fingerprint of its certificate, and nothing is signed with another key. A project of your
own makes its key, and writes its fingerprint there.

**Keep a copy of the key apart, for ever.** GitHub never shows a secret again, and without the key nobody can update the app.

### The same key on Google Play

Android refuses to update an app with one signed by another key. Give Google this key when you create the app, and people can go from the
file to Google Play and back without pairing their phone again. In the Play Console, **App signing** offers it for a new app, and
[only before its first release](https://support.google.com/googleplay/android-developer/answer/9842756) to open testing or production. Do it before
the first upload. EAS then signs what you upload with a key of its own, the "upload key".

## An update

1. Make the release of Bragnan as usual: the version of the app follows it.
2. `eas build --profile production --platform all`, try it, then `eas submit`.
3. Submit it for review in both consoles.

An instance older or newer than the app is normal: people update their servers when they want.
