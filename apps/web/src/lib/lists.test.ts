import { readFileSync, readdirSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "..");
const ours = join("components", "Select.tsx");

/** Mantine's own lists: typing goes over what is chosen, and a long one may not be searchable. */
const REPLACED = /\b(Select|MultiSelect|NativeSelect|ComboboxPopover)\b/;

/** Every `.tsx` file that takes one of them from Mantine, as `file: names`. */
function mantineLists(dir = root): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return mantineLists(path);
    const name = relative(root, path);
    if (!entry.name.endsWith(".tsx") || name === ours) return [];
    const imports = readFileSync(path, "utf8").matchAll(/import \{([^}]*)\} from "@mantine\/core"/g);
    return [...imports]
      .flatMap((m) => (m[1] ?? "").split(","))
      .filter((x) => REPLACED.test(x))
      .map((x) => `${name}: ${x.trim()}`);
  });
}

describe("lists", () => {
  it("are all ours, which have their own search once they are long (AGENTS.md, Lists)", () => {
    expect(mantineLists()).toEqual([]);
  });
});
