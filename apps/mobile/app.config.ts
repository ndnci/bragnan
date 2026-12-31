import type { ExpoConfig } from "expo/config";
import * as recording from "./recording";

// Builds that want remote notifications set their own Expo project (EAS) and app identifiers:
// nothing here points at a hosted service by default.
const projectId = process.env.BRAGNAN_EAS_PROJECT_ID;
const bundle = process.env.BRAGNAN_APP_ID ?? "com.bragnan.app";
/** The path of the google-services.json of a Firebase project: Android hands out no push token without one. */
const firebase = process.env.BRAGNAN_GOOGLE_SERVICES_FILE;
/** The privacy policy that the app opens. The one of the official app speaks of that app only: another build gives its own. */
const policy =
  process.env.BRAGNAN_PRIVACY_POLICY_URL ??
  (bundle === "com.bragnan.app" ? "https://www.bragnan.com/legal/app" : undefined);
/** Where the app sends an answer that a person reports as offensive (ADR-0248). The official app writes to the site of Bragnan; another build gives its own, or shows no way to report. */
const reports =
  process.env.BRAGNAN_ANSWER_REPORTS_URL ??
  (bundle === "com.bragnan.app" ? "https://www.bragnan.com/api/v1/answer-reports" : undefined);
/** Who signs the app of an iPhone, its widgets and that of the watch. Not needed for a simulator. */
const team = process.env.BRAGNAN_APPLE_TEAM_ID;

/** Why the app asks, as the phone says it. */
const CAMERA = "Scan the pairing code of your Bragnan instance, and take pictures to send to your assistant.";
const MICROPHONE =
  "Talk to your assistant when you touch the microphone, or say the phrase that wakes it if you turned that on.";
/** Each time the assistant asks for one of these and the person says yes (ADR-0171). */
const POSITION = "Send where you are to your assistant when it asks and you say yes.";
const CONTACTS = "Send a contact that you choose to your assistant when it asks.";
const CALENDARS =
  "Send what your calendars hold to your assistant, and add an event, when it asks and you say yes.";
/** Only for who turns Health data on (ADR-0217). */
const HEALTH =
  "Send a summary of each day (steps, sleep, heart rate, weight, workouts) to your own Bragnan, so that your assistant can answer questions about it.";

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

/**
 * The number by which a phone and the stores know which build is newer, whoever made it: ADR-0246. A store refuses
 * the same one twice, so a second build of one version sets `BRAGNAN_APP_BUILD`, from 1 to 9.
 */
const buildOf = (version: string) => {
  const [major = 0, minor = 0, patch = 0] = version.replace(/-.*$/, "").split(".").map(Number);
  return ((major * 100 + minor) * 100 + patch) * 10 + Number(process.env.BRAGNAN_APP_BUILD ?? 0);
};

const app = { version: "0.32.1" };

const config: ExpoConfig = {
  name: "Bragnan",
  slug: "bragnan",
  scheme: "bragnan",
  version: app.version,
  orientation: "portrait",
  userInterfaceStyle: "automatic",
  // Made from docs/assets/brand by scripts/brand-assets.mjs.
  icon: "./assets/icon.png",
  ios: {
    bundleIdentifier: bundle,
    buildNumber: String(buildOf(app.version)),
    ...(team && { appleTeamId: team }),
    // An iPad runs the app as an iPhone does. Its own layout comes first, then this: the App Store asks
    // for pictures of what an app says it supports.
    supportsTablet: false,
    // What the app and its widgets share (targets/widgets). The share sheet has the same one.
    entitlements: { "com.apple.security.application-groups": [`group.${bundle}`] },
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
    versionCode: buildOf(app.version),
    ...(firebase && { googleServicesFile: firebase }),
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
      // Health Connect asks the person for each, when they turn Health data on.
      "android.permission.health.READ_STEPS",
      "android.permission.health.READ_SLEEP",
      "android.permission.health.READ_HEART_RATE",
      "android.permission.health.READ_RESTING_HEART_RATE",
      "android.permission.health.READ_WEIGHT",
      "android.permission.health.READ_EXERCISE",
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
    [
      "expo-build-properties",
      {
        // Android 8: Health Connect does not go below.
        android: { extraProguardRules: KEEP_GL, minSdkVersion: 26 },
      },
    ],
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
    // The videos and the sounds of a page: only while the app is open, as above.
    ["expo-video", { supportsBackgroundPlayback: false, supportsPictureInPicture: false }],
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
    // Before the one of Health Connect, to run after it.
    "./plugins/health-reasons.js",
    // Read only, and only while the app is open.
    "react-native-health-connect",
    [
      "@kingstinct/react-native-healthkit",
      { NSHealthShareUsageDescription: HEALTH, NSHealthUpdateUsageDescription: false, background: false },
    ],
    // The widgets of an iPhone and the app of its watch (targets/), then their texts. Those of Android are in modules/glance.
    "@bacons/apple-targets",
    "./plugins/glance-texts.js",
    ["expo-notifications", { icon: "./assets/notification-icon.png", color: "#5b3dff" }],
  ],
  experiments: { typedRoutes: false },
  // Whether there is a demo to try (src/demo).
  extra: {
    demo: recording.there,
    // Whether an Android phone can be handed a push token (src/native.ts).
    androidPush: Boolean(firebase),
    // What the app opens as its privacy policy (src/ui/PolicyLink.tsx).
    ...(policy && { policy }),
    ...(reports && { reports }),
    ...(projectId && { eas: { projectId } }),
  },
};

export default config;
