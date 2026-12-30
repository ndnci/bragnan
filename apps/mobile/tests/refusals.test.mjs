// An action that fails says so: beside its button, or over the screen (`useRefused`).
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");
/** Shown by another file than the one that makes it, which says the failure. */
const ELSEWHERE = {
  "layout.ts keep": "app/layout-make.tsx",
  "layout.ts forget": "app/layouts.tsx",
  "ui/composer/message.ts keep": "ui/composer/More.tsx",
  "ui/composer/message.ts clear": "ui/composer/More.tsx, and over the screen for the chip",
};

/** What is between the bracket at `from` and the one that closes it. */
function within(text, from) {
  let depth = 0;
  for (let i = from; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}" && --depth === 0) return text.slice(from, i);
  }
  return text.slice(from);
}

test("no action fails in silence", () => {
  const silent = ["app", "src"].flatMap((dir) =>
    readdirSync(join(root, dir), { recursive: true })
      .filter((file) => /\.tsx?$/.test(file))
      .flatMap((file) => {
        const text = readFileSync(join(root, dir, file), "utf8");
        return [...text.matchAll(/const (\w+) = useMutation\(/g)]
          .filter(([all, name], i, found) => {
            const made = within(text, found[i].index + all.length);
            // A handler of its own, or one it shares with others (`...settled`).
            const shared = [...made.matchAll(/\.\.\.(\w+)/g)].some(([, from]) => {
              const at = text.indexOf(`const ${from} = {`);
              return at >= 0 && within(text, text.indexOf("{", at)).includes("onError");
            });
            const sent = [...text.matchAll(new RegExp(`\\b${name}\\.mutate\\(`, "g"))];
            return !(
              made.includes("onError") ||
              shared ||
              new RegExp(`\\b${name}\\.(error|isError)\\b`).test(text) ||
              (sent.length > 0 && sent.every((m) => text.slice(m.index, m.index + 300).includes("onError")))
            );
          })
          .map(([, name]) => `${file} ${name}`);
      }),
  );
  assert.deepEqual(silent, Object.keys(ELSEWHERE));
});
