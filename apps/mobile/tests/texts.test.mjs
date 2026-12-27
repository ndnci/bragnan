// Every text a screen names is in the app's catalog. The phone app has its own, with only some texts of the web app
// (`shared`): one that is missing shows its key, and neither the types nor a build says so.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");
const messages = createRequire(import.meta.url).resolve("@bragnan/i18n/messages/mobile/en.json");
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const catalog = { ...read(messages), shared: read(join(messages, "../../shared/mobile.json")).en };
const has = (path) => path.split(".").reduce((at, key) => at?.[key], catalog) !== undefined;

test("every text a screen names is in the catalog", () => {
  let looked = 0;
  const missing = [];
  for (const dir of ["app", "src"])
    for (const file of readdirSync(join(root, dir), { recursive: true }).filter((f) => /\.tsx?$/.test(f))) {
      const text = readFileSync(join(root, dir, file), "utf8");
      /** What each name stands for in this file: two components may give the same name to two parts. */
      const parts = new Map();
      for (const [, name, part] of text.matchAll(/const (\w+) = useTranslations\((?:"([\w.]+)")?\)/g))
        parts.set(name, [...(parts.get(name) ?? []), part ?? ""]);
      for (const [name, spaces] of parts)
        for (const [, key] of text.matchAll(
          new RegExp(`(?<![\\w.])${name}(?:\\.rich)?\\(\\s*"([\\w.]+)"`, "g"),
        )) {
          looked++;
          if (!spaces.some((s) => has(s ? `${s}.${key}` : key)))
            missing.push(`${dir}/${file}: ${spaces.join(" or ")}.${key}`);
        }
    }
  assert.ok(looked > 500, `only ${looked} texts were looked at`);
  assert.deepEqual(missing, []);
});
