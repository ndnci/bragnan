import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

/** A button of Mantine that opens something in place, up to the end of its first tag. */
const BY_HAND = /<Button\b(?:[^>]|=>)*?\baria-expanded\b/g;

/** Opens a window on some screens and a text under it on others, with an arrow of its own. */
const APART = [join("components", "run", "ModelTrouble.tsx")];

it("a button that shows what is under it looks open once it is (components/Unfold.tsx)", () => {
  const root = join(__dirname, "..");
  const found = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".tsx") && file !== join("components", "Unfold.tsx"))
    .filter((file) => readFileSync(join(root, file), "utf8").match(BY_HAND));
  expect(found).toEqual(APART);
});
