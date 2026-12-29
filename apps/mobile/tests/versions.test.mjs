// Expo's native parts are compiled together: a phone app with one of them from another release
// installs, passes the type check, and stops when it opens. Expo ships the list of what goes with
// each of its releases, so an update that moves only some of them fails here.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { test } from "node:test";

const require = createRequire(import.meta.url);
const app = require("../package.json");
const installed = require("expo/package.json").version;
const wanted = require("expo/bundledNativeModules.json");

/** Whether an exact version is the one of the list, or a later fix when the list allows it ("~"). */
function fits(version, range) {
  const [major, minor, patch] = version.split(".").map(Number);
  const [m, n, p] = range.replace(/^~/, "").split(".").map(Number);
  return major === m && minor === n && (range.startsWith("~") ? patch >= p : patch === p);
}

test("every package is the one its Expo release was made with", () => {
  const wrong = Object.entries(app.dependencies)
    .filter(([name, version]) => wanted[name] && !fits(version, wanted[name]))
    .map(([name, version]) => `${name} is ${version}, Expo ${installed} goes with ${wanted[name]}`);
  assert.deepEqual(wrong, []);
});

test("the list still covers what the app is made of", () => {
  for (const name of ["react", "react-native", "expo-router"]) assert.ok(wanted[name], name);
});

test("store builds use the tools of the repository", () => {
  const { node, pnpm } = require("../eas.json").build.base;
  assert.equal(`pnpm@${pnpm}`, require("../../../package.json").packageManager);
  assert.equal(node.split(".")[0], readFileSync(new URL("../../../.nvmrc", import.meta.url), "utf8").trim());
});

test("a newer version is a newer build for the phone and the stores", () => {
  // As Expo reads it.
  const { exp: config } = require("expo/config").getConfig(join(import.meta.dirname, ".."));
  const [major, minor, patch] = config.version.replace(/-.*$/, "").split(".").map(Number);
  assert.ok(minor < 100 && patch < 100);
  assert.equal(config.android.versionCode, major * 100_000 + minor * 1_000 + patch * 10);
  assert.equal(config.ios.buildNumber, String(config.android.versionCode));
});
