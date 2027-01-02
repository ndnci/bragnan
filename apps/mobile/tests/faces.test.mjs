/** The drawn avatars of the phone app are those of the web: `node apps/mobile/scripts/faces.mjs` after a change. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { faces } from "../scripts/faces.mjs";

test("the phone app draws the faces of the web", () => {
  assert.equal(readFileSync(new URL("../src/ui/faces.ts", import.meta.url), "utf8"), faces());
});
