import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

const root = join(__dirname, "..");

it("a line of a menu that is chosen or not is a MenuChoice: the item of Mantine drops the role it is given", () => {
  const given = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((f) => f.endsWith(".tsx"))
    .filter((f) => /<Menu(?:\.Sub)?\.Item\b(?:[^>]|=>)*?\srole=/.test(readFileSync(join(root, f), "utf8")));
  expect(given).toEqual([]);
});
