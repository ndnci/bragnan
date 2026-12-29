# ADR-0246: The Android app in each release

- Status: accepted
- Date: 2026-12-29

## Context

ADR-0129 wanted the phone app as a file to download too, made by hand with EAS Build and signed with the key that Expo keeps. No
file was ever made. People ask for one on GitHub: they host Bragnan themselves, and some have no Google Play.

Android updates an app only with one signed by the same key. An app installed from Google Play is signed by Google with
a key of its own, unless the maker of a new app gives theirs before its first release there.

## Decision

- **Each release has the Android app**, `bragnan-android.apk`, with its SHA-256 and its build provenance attestation. Each one, even when the
  app did not change: it has the version of the server beside it.
- **It is built by the workflow that already builds it for a pull request** (`mobile.yml`), signed, opened in an emulator, where its demo
  has to run. This goes on beside the release, which does not wait for it and is whole without it.
- **One key for the file and for Google Play**, ours. It is in the secrets of the repository, and its maintainer keeps a copy
  apart. `scripts/sign-android.sh` refuses to sign with another one: the fingerprint of its certificate is in
  `apps/mobile/android-certificate.sha256`. Google gets a copy when Play App Signing is set up, before the first release there.
- **The build number comes from the version** (0.26.0 is 26000), for the file and for both stores. It was counted by Expo, which knows nothing of
  the file: a phone would have refused the update from one to the other.
- **No copy without the parts of Google**, for now. F-Droid builds the apps itself and refuses Firebase and Google Play Services
  ([its policy](https://f-droid.org/docs/Inclusion_Policy/)); notifications, the scan of a code and the position use them.

This amends ADR-0129: no workflow held a key of the app.

## Consequences

- Whoever can change a workflow of the repository and run it could sign an app with this key. Only the maintainers can.
- A lost key ends the updates: people would install the app again and pair their phone again.
- The file does not update itself. The guide says how to get the next one.
- Notifications need a project of Expo and one of Firebase, which the workflow gives to the signed build alone. In a copy of the repository without them, the app
  is built all the same, and says that it cannot be notified.
- Its native parts are compressed, half the size to download. Android unpacks them when it installs the app, which then takes more room on the phone.
