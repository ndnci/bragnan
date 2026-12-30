import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

it("every Popover is the one of components/Popover.tsx, where a menu of its own is not outside", () => {
  const root = join(__dirname, "..");
  const theirs = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".tsx") && file !== join("components", "Popover.tsx"))
    .filter((file) =>
      /import \{[^}]*\bPopover\b[^}]*\} from "@mantine\/core"/.test(readFileSync(join(root, file), "utf8")),
    );
  expect(theirs).toEqual([]);
});
