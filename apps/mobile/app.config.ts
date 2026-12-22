import type { ExpoConfig } from "expo/config";

// Builds that want remote notifications set their own Expo project (EAS) and app identifiers:
// nothing here points at a hosted service by default.
const projectId = process.env.BRAGNAN_EAS_PROJECT_ID;
const bundle = process.env.BRAGNAN_APP_ID ?? "org.bragnan.app";

const config: ExpoConfig = {
  name: "Bragnan",
  slug: "bragnan",
  scheme: "bragnan",
  version: "0.8.1",
  orientation: "portrait",
  userInterfaceStyle: "automatic",
  // Made from docs/assets/brand by scripts/brand-assets.mjs.
  icon: "./assets/icon.png",
  ios: {
    bundleIdentifier: bundle,
    supportsTablet: true,
    infoPlist: {
      NSCameraUsageDescription: "Scan the pairing code shown by your Bragnan instance.",
      NSMicrophoneUsageDescription: "Talk to your assistant when you hold the microphone button.",
    },
  },
  android: {
    package: bundle,
    adaptiveIcon: { foregroundImage: "./assets/adaptive-icon.png", backgroundColor: "#05021a" },
    permissions: ["CAMERA", "RECORD_AUDIO", "POST_NOTIFICATIONS"],
    blockedPermissions: ["ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION", "READ_CONTACTS"],
  },
  plugins: [
    "expo-router",
    "expo-secure-store",
    // Said, although it is the default: Expo Go reads it here to lay Arabic out from right to left.
    ["expo-localization", { supportsRTL: true }],
    [
      "expo-splash-screen",
      {
        image: "./assets/splash-icon.png",
        imageWidth: 180,
        resizeMode: "contain",
        backgroundColor: "#05021a",
      },
    ],
    ["expo-camera", { cameraPermission: "Scan the pairing code shown by your Bragnan instance." }],
    ["expo-audio", { microphonePermission: "Talk to your assistant when you hold the microphone button." }],
    ["expo-notifications", { icon: "./assets/notification-icon.png", color: "#5b3dff" }],
  ],
  experiments: { typedRoutes: false },
  extra: projectId ? { eas: { projectId } } : {},
};

export default config;
