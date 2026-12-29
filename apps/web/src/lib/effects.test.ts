import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

/** An effect in one expression gives its value back to React, and what scrolls gives a promise in a recent browser. */
const GIVES_BACK = /use(?:Layout)?Effect\(\s*\(\) =>\s*[\w.?!()[\]]*\.scroll(?:IntoView|To|By)?\(/;

it("no effect gives back what scrolling returns: React would call it as its end, and fail", () => {
  expect("useEffect(() => box.current?.scrollIntoView(), []);").toMatch(GIVES_BACK);
  const root = join(__dirname, "..");
  const found = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.tsx?$/.test(file) && !file.includes(".test."))
    .filter((file) => GIVES_BACK.test(readFileSync(join(root, file), "utf8")));
  expect(found).toEqual([]);
});
