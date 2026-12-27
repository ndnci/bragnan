/** The widgets of an iPhone (ADR-0220). They read what the app left in the folder that both share. */
/** @type {import("@bacons/apple-targets/app.plugin").ConfigFunction} */
module.exports = (config) => ({
  type: "widget",
  name: "BragnanWidgets",
  displayName: "Bragnan",
  bundleIdentifier: ".widgets",
  deploymentTarget: "16.4",
  entitlements: {
    "com.apple.security.application-groups": config.ios.entitlements["com.apple.security.application-groups"],
  },
  // The colours of src/ui/theme.ts.
  colors: {
    accent: { light: "#5b4bbd", dark: "#b9b1ff" },
    surface: { light: "#ffffff", dark: "#141722" },
    muted: { light: "#585470", dark: "#9194a7" },
    onAccent: { light: "#ffffff", dark: "#0b0d13" },
  },
});
