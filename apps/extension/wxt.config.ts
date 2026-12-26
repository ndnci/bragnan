import { defineConfig } from "wxt";

// Development and test builds may reach plain-HTTP instances and come with host permissions
// already granted for the origins listed in WXT_BRAGNAN_HOSTS (space-separated match patterns).
// Release builds ask for the instance's origin at pairing time, and for nothing else.
const extraHosts = (process.env.WXT_BRAGNAN_HOSTS ?? "").split(/\s+/).filter(Boolean);
// Firefox needs a stable add-on id; builds of your own set theirs.
const geckoId = process.env.BRAGNAN_GECKO_ID ?? "{b6a7c2e4-3f1d-4c8a-9e57-2d0f8b1a6c39}";

export default defineConfig({
  srcDir: "src",
  outDir: process.env.WXT_OUT_DIR ?? ".output",
  // Manifest V3 for Chrome and Firefox alike.
  manifestVersion: 3,
  modules: ["@wxt-dev/module-react"],
  imports: false,
  zip: {
    artifactTemplate: "bragnan-extension-{{version}}-{{browser}}.zip",
    sourcesTemplate: "bragnan-extension-{{version}}-sources.zip",
  },
  hooks: {
    // The toolbar button's tooltip, translated (WXT would use the popup's <title>).
    "build:manifestGenerated": (_wxt, manifest) => {
      if (manifest.action) manifest.action.default_title = "__MSG_action__";
    },
  },
  manifest: ({ browser }) => ({
    name: "__MSG_name__",
    description: "__MSG_description__",
    default_locale: "en",
    permissions: ["activeTab", "scripting", "storage", "contextMenus", "alarms"],
    optional_host_permissions: ["https://*/*", "http://*/*"],
    ...(extraHosts.length ? { host_permissions: extraHosts } : {}),
    commands: {
      _execute_action: { suggested_key: { default: "Alt+Shift+B" }, description: "__MSG_action__" },
    },
    ...(browser === "firefox"
      ? { browser_specific_settings: { gecko: { id: geckoId, strict_min_version: "128.0" } } }
      : { minimum_chrome_version: "121" }),
  }),
});
