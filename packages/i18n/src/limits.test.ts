import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import limits from "../../../contracts/limits.json";
import { locales } from "./index";
import { LIMIT, limit, withLimits } from "./limits";

type Entry = {
  value: number;
  measured?: string;
  file?: string;
  find?: string;
  per?: number;
  minus?: number;
};
type Tree = { [key: string]: string | Tree };

const root = join(__dirname, "..", "..", "..");
const { $comment: _, ...entries } = limits;
const named = Object.entries(entries) as [string, Entry][];
const catalog = (locale: string, app = "") =>
  JSON.parse(readFileSync(join(__dirname, "..", "messages", app, `${locale}.json`), "utf8")) as Tree;

/** The limits each text names, sorted: a language may say them in another order. */
function namedIn(tree: Tree, prefix = "", out = new Map<string, string[]>()) {
  for (const [key, value] of Object.entries(tree)) {
    if (typeof value !== "string") namedIn(value, `${prefix}${key}.`, out);
    else if (value.includes("{$"))
      out.set(prefix + key, [...value.matchAll(LIMIT)].map((m) => m[1] ?? "").sort());
  }
  return out;
}

/** A number as code writes it: `25 * 1024 * 1024`, `512 << 20`, `10_000`. */
function written(code: string): number {
  const text = /^[\d_]+(?:\s*(?:\*|<<)\s*[\d_]+)*/.exec(code)?.[0];
  if (!text) throw new Error(`No number in: ${code.slice(0, 40)}`);
  return text
    .replaceAll("_", "")
    .split(/\s*(\*|<<)\s*/)
    .reduce((total, part, i, all) => {
      if (i % 2 === 1) return total;
      if (i === 0) return Number(part);
      return all[i - 1] === "*" ? total * Number(part) : total * 2 ** Number(part);
    }, 0);
}

describe("the numbers the texts give", () => {
  it.each(named.filter(([, l]) => l.file))("%s is the one of the code", (_name, l) => {
    const code = readFileSync(join(root, l.file ?? ""), "utf8");
    const at = code.split(l.find ?? "");
    // Found nowhere, the code has moved; found twice, nothing says which one counts.
    expect(at.length, `"${l.find}" in ${l.file}`).toBe(2);
    expect(written(at[1] ?? "") / (l.per ?? 1) - (l.minus ?? 0)).toBe(l.value);
  });

  it("say where they come from", () => {
    expect(named.filter(([, l]) => !l.measured === !(l.file && l.find)).map(([name]) => name)).toEqual([]);
  });

  it("are all used, and all known", () => {
    const used = new Set([...namedIn(catalog("en")).values()].flat());
    expect([...used].sort()).toEqual(named.map(([name]) => name).sort());
  });

  for (const app of ["", "mobile", "extension", "desktop", "demo"]) {
    it.each([...locales])(`${app || "web"}, %s names the same ones as English`, (locale) => {
      expect(Object.fromEntries(namedIn(catalog(locale, app)))).toEqual(
        Object.fromEntries(namedIn(catalog("en", app))),
      );
    });
  }

  it("are written as each language writes numbers", () => {
    expect(limit("skillCharacters", "en")).toBe("20,000");
    expect(limit("skillCharacters", "de")).toBe("20.000");
    expect(limit("browserImageGb", "fr")).toBe("2,6");
    expect(limit("skillCharacters", "ar")).toMatch(/^20\D000$/);
    expect(withLimits({ a: { b: "Up to {$documentMb} MB, {name}" } }, "en")).toEqual({
      a: { b: "Up to 25 MB, {name}" },
    });
    expect(() => limit("nothing", "en")).toThrow();
    expect(() => limit("$comment", "en")).toThrow();
  });
});
