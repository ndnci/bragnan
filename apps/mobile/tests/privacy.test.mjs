// Android asks an app why it reads health data: WhyActivity answers, and it alone, or the person has to choose
// between two entries that both say Bragnan, one of which explains nothing.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { test } from "node:test";

const { withoutMain } = createRequire(import.meta.url)("../plugins/health-reasons.js");
const root = join(import.meta.dirname, "..");
const read = (path) => readFileSync(join(root, path), "utf8");

const filter = (name) => ({ action: [{ $: { "android:name": name } }] });

test("the main screen no longer answers for health data, and keeps the rest", () => {
  const app = {
    activity: [
      {
        $: { "android:name": ".MainActivity" },
        "intent-filter": [
          filter("android.intent.action.MAIN"),
          filter("androidx.health.ACTION_SHOW_PERMISSIONS_RATIONALE"),
        ],
      },
    ],
    "activity-alias": [
      { $: { "android:name": "ViewPermissionUsageActivity" } },
      { $: { "android:name": "Other" } },
    ],
  };
  withoutMain({ manifest: { application: [app] } });
  assert.deepEqual(app.activity[0]["intent-filter"], [filter("android.intent.action.MAIN")]);
  assert.deepEqual(
    app["activity-alias"].map((a) => a.$["android:name"]),
    ["Other"],
  );
});

test("the plugin runs after the one it corrects, and WhyActivity answers both questions", () => {
  const config = read("app.config.ts");
  const mine = config.indexOf('"./plugins/health-reasons.js"');
  assert.ok(mine > 0 && mine < config.indexOf('"react-native-health-connect"'));
  const manifest = read("modules/glance/android/src/main/AndroidManifest.xml");
  for (const action of ["ACTION_SHOW_PERMISSIONS_RATIONALE", "VIEW_PERMISSION_USAGE"])
    assert.ok(manifest.includes(action), action);
});
