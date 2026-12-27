/** Bragnan on an Apple Watch (ADR-0220): ask by voice, read and hear the answer. */
/** @type {import("@bacons/apple-targets/app.plugin").ConfigFunction} */
module.exports = () => ({
  type: "watch",
  name: "BragnanWatch",
  displayName: "Bragnan",
  bundleIdentifier: ".watchkitapp",
  deploymentTarget: "10.0",
  icon: "../../assets/icon.png",
  colors: { accent: "#b9b1ff" },
});
