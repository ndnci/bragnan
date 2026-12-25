import type { ExpoConfig } from "expo/config";
import * as recording from "./recording";

// Builds that want remote notifications set their own Expo project (EAS) and app identifiers:
// nothing here points at a hosted service by default.
const projectId = process.env.BRAGNAN_EAS_PROJECT_ID;
const bundle = process.env.BRAGNAN_APP_ID ?? "com.bragnan.app";

/** Why the app asks, as the phone says it. */
const CAMERA = "Scan the pairing code of your Bragnan instance, and take pictures to send to your assistant.";
const MICROPHONE =
  "Talk to your assistant when you touch the microphone, or say the phrase that wakes it if you turned that on.";
/** Each time the assistant asks for one of these and the person says yes (ADR-0171). */
const POSITION = "Send where you are to your assistant when it asks and you say yes.";
const CONTACTS = "Send a contact that you choose to your assistant when it asks.";
const CALENDARS =
  "Send what your calendars hold to your assistant, and add an event, when it asks and you say yes.";

/**
 * What R8 must leave in a release build: without it, the app stops when the sphere is drawn. These are the rules
 * expo-gl has by itself from its version 59, to be taken out here then.
 */
const KEEP_GL = `
-keepclassmembers class expo.modules.gl.GLView {
  public <init>(android.content.Context, expo.modules.kotlin.AppContext);
}
-keepclassmembers class expo.modules.gl.GLContext {
  public void flush();
}
`;

const config: ExpoConfig = {
  name: "Bragnan",
  slug: "bragnan",
  scheme: "bragnan",
  version: "0.13.0",
  orientation: "portrait",
  userInterfaceStyle: "automatic",
  // Made from docs/assets/brand by scripts/brand-assets.mjs.
  icon: "./assets/icon.png",
  ios: {
    bundleIdentifier: bundle,
    // An iPad runs the app as an iPhone does. Its own layout comes first, then this: the App Store asks
    // for pictures of what an app says it supports.
    supportsTablet: false,
    infoPlist: {
      // HTTPS, and the check of the instance's signature: nothing to declare at each upload.
      ITSAppUsesNonExemptEncryption: false,
      NSCameraUsageDescription: CAMERA,
      NSMicrophoneUsageDescription: MICROPHONE,
      NSLocationWhenInUseUsageDescription: POSITION,
      NSContactsUsageDescription: CONTACTS,
      NSCalendarsFullAccessUsageDescription: CALENDARS,
      // Before iOS 17.
      NSCalendarsUsageDescription: CALENDARS,
    },
  },
  android: {
    package: bundle,
    adaptiveIcon: { foregroundImage: "./assets/adaptive-icon.png", backgroundColor: "#05021a" },
    // Written here rather than by the plugins of the packages, which ask for more: to write contacts and calendars,
    // reminders, a position in the background.
    permissions: [
      "CAMERA",
      "RECORD_AUDIO",
      "POST_NOTIFICATIONS",
      "ACCESS_COARSE_LOCATION",
      "ACCESS_FINE_LOCATION",
      "READ_CONTACTS",
      "READ_CALENDAR",
    ],
    blockedPermissions: [
      "ACCESS_BACKGROUND_LOCATION",
      "WRITE_CONTACTS",
      "WRITE_CALENDAR",
      // The project Expo makes has it, for the errors of a development build.
      "SYSTEM_ALERT_WINDOW",
    ],
  },
  plugins: [
    "expo-router",
    ["expo-build-properties", { android: { extraProguardRules: KEEP_GL } }],
    "expo-secure-store",
    // Said, although it is the default: Expo Go reads it here to lay Arabic out from right to left.
    ["expo-localization", { supportsRTL: true }],
    [
      "expo-splash-screen",
      // Only the colour of the app, which is there at once with the shape of what it loads. Both
      // systems want a launch screen; without a picture it is not seen as one.
      { backgroundColor: "#f4f3f9", dark: { backgroundColor: "#0b0d13" } },
    ],
    ["expo-camera", { cameraPermission: CAMERA }],
    // An answer is read while the app is open. Both stores want a reason for playing in the background,
    // which is otherwise declared by itself.
    ["expo-audio", { microphonePermission: MICROPHONE, enableBackgroundPlayback: false }],
    [
      "expo-image-picker",
      {
        cameraPermission: CAMERA,
        microphonePermission: MICROPHONE,
        photosPermission: "Attach the pictures and videos you choose to a message.",
      },
    ],
    [
      "expo-speech-recognition",
      {
        microphonePermission: MICROPHONE,
        speechRecognitionPermission: "Turn what you say into text when you talk to your assistant.",
      },
    ],
    [
      "expo-sharing",
      {
        // Other apps can share with this one (src/incoming.ts).
        android: { enabled: true, singleShareMimeTypes: ["*/*"], multipleShareMimeTypes: ["*/*"] },
        ios: {
          enabled: true,
          activationRule: {
            supportsText: true,
            supportsWebUrlWithMaxCount: 1,
            supportsImageWithMaxCount: 10,
            supportsMovieWithMaxCount: 10,
            supportsFileWithMaxCount: 10,
          },
        },
      },
    ],
    ["expo-notifications", { icon: "./assets/notification-icon.png", color: "#5b3dff" }],
  ],
  experiments: { typedRoutes: false },
  // Whether there is a demo to try (src/demo).
  extra: {
    demo: recording.there,
    ...(projectId && { eas: { projectId } }),
  },
};

export default config;
