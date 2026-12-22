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

/** What has a list of its own (`LicenseSelect`, `CurrencySelect`, `CountrySelect`, `ModelSelect`…). */
const KNOWN =
  /label=\{\w+\("(?:[\w.]+\.)?(license|currency|country|region|model|sttModel|ttsModel|branch)"\)\}/i;

/** Fields to type in, for something whose values are known, as `file: name`. */
function typedKnown(dir = root): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return typedKnown(path);
    if (!entry.name.endsWith(".tsx")) return [];
    const fields = readFileSync(path, "utf8").matchAll(/<(?:TextInput|Autocomplete|TagsInput)\b[\s\S]*?\/>/g);
    return [...fields].flatMap((m) => {
      const name = KNOWN.exec(m[0])?.[1];
      return name ? [`${relative(root, path)}: ${name}`] : [];
    });
  });
}

/** Radio buttons made from data: a list by another name, which grows with it. Fixed choices, named in
 * capitals (`MODES`) or written there, may stay radio buttons when each one is described. */
function radiosOfData(dir = root): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return radiosOfData(path);
    if (!entry.name.endsWith(".tsx")) return [];
    const groups = readFileSync(path, "utf8").matchAll(/<Radio\.Group\b[\s\S]*?<\/Radio\.Group>/g);
    return [...groups].flatMap(([body]) =>
      [...body.matchAll(/([\w.()[\]" ]+)\.map\(/g)]
        .map((m) => (m[1] ?? "").trim())
        .filter((list) => !/^\(?\[|as const\)$|^[A-Z][A-Z_]+$/.test(list))
        .map((list) => `${relative(root, path)}: ${list}`),
    );
  });
}

describe("lists", () => {
  it("are never radio buttons made from data, such as the models of a provider", () => {
    expect(radiosOfData()).toEqual([]);
  });

  it("are offered wherever the values are known: nobody types a license or a currency", () => {
    expect(typedKnown()).toEqual([]);
  });

  it("are all ours, which have their own search once they are long (AGENTS.md, Lists)", () => {
    expect(mantineLists()).toEqual([]);
  });
});
