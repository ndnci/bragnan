import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, it } from "vitest";

const src = resolve(import.meta.dirname, "..");

it("arrows are turned for right-to-left pages in one place only, the style sheet", () => {
  const css = readFileSync(join(src, "app/globals.css"), "utf8");
  expect(css).toContain(".tabler-icon-arrow-left");
  // Turned twice, an arrow points the wrong way again.
  const twice = readdirSync(src, { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".tsx"))
    .flatMap((file) =>
      [
        ...readFileSync(join(src, file), "utf8").matchAll(/<Icon(?:Arrow|Chevron)(?:Left|Right)\b[^>]*rtl:/g),
      ].map(() => file),
    );
  expect(twice).toEqual([]);
});
