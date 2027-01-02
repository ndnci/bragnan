// The engine of the phone app (Hermes) is not the one of a browser nor of these tests: a screen that calls what it does not have
// stops with an error, and only on a phone. What is refused here was missing there, or is too recent to count on.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "../../..");
const ON_THE_PHONE = [
  "apps/mobile/app",
  "apps/mobile/src",
  ...["client", "demo", "i18n", "maps", "presence", "wake"].map((name) => `packages/${name}/src`),
];
const MISSING =
  /\.(toSorted|toReversed|toSpliced)\(|\b(Object|Map)\.groupBy\(|\bArray\.fromAsync\(|\bPromise\.(withResolvers|try)\(|\bIntl\.Segmenter\b/;

test("the phone app calls nothing that its engine does not have", () => {
  const calls = ON_THE_PHONE.flatMap((dir) =>
    readdirSync(join(root, dir), { recursive: true })
      .filter((file) => /\.tsx?$/.test(file) && !/\.test\.tsx?$/.test(file))
      .flatMap((file) =>
        readFileSync(join(root, dir, file), "utf8")
          .split("\n")
          .flatMap((line, i) => (MISSING.test(line) ? [`${dir}/${file}:${i + 1}`] : [])),
      ),
  );
  assert.deepEqual(calls, [], "write `[...list].sort()` or `[...list].reverse()` instead");
});
