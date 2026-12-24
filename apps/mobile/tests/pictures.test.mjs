// React Native 0.88 loses, on Android, the headers given with the address of a picture: asked with this phone's access
// that way, no picture of the instance is ever shown. They are fetched, then shown from this phone (src/native.ts).
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

test("no picture is shown from an address with headers", () => {
  for (const folder of ["src", "app"]) {
    const root = new URL(`../${folder}/`, import.meta.url);
    for (const name of readdirSync(root, { recursive: true }).filter((n) => /\.tsx?$/.test(n)))
      assert.doesNotMatch(readFileSync(new URL(name, root), "utf8"), /\buri:[^}]*\bheaders:/, name);
  }
});
