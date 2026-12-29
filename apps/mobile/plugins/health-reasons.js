/**
 * Android opens an app to have it say why it reads health data. The plugin of react-native-health-connect sends that to the main
 * screen, which cannot tell it from being opened: it is taken out here, and WhyActivity of modules/glance answers instead,
 * with the screen on privacy. In the list of plugins it comes before the other one: the last of the list runs first.
 */
const { withAndroidManifest } = require("expo/config-plugins");

const ASKED = "androidx.health.ACTION_SHOW_PERMISSIONS_RATIONALE";
const ALIAS = "ViewPermissionUsageActivity";

const asks = (filter) => (filter.action ?? []).some((a) => a.$["android:name"] === ASKED);

/** The manifest of the app, without what the other plugin put in it. */
function withoutMain(manifest) {
  for (const app of manifest.manifest.application ?? []) {
    app["activity-alias"] = (app["activity-alias"] ?? []).filter((a) => a.$["android:name"] !== ALIAS);
    for (const activity of app.activity ?? [])
      if (activity["intent-filter"])
        activity["intent-filter"] = activity["intent-filter"].filter((f) => !asks(f));
  }
  return manifest;
}

module.exports = function withHealthReasons(config) {
  return withAndroidManifest(config, (c) => {
    c.modResults = withoutMain(c.modResults);
    return c;
  });
};
Object.assign(module.exports, { withoutMain });
