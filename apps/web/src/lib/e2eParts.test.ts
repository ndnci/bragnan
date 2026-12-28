import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { PARTS, leftOut, partsOf, titles } from "../../e2e/parts";

const story = readFileSync(join(__dirname, "../../e2e/presence.spec.ts"), "utf8");

/** What Playwright compares a pattern with: the project, the file, then the title. */
const full = (title: string) => `chromium presence.spec.ts ${title}`;

/** The titles a part tells, in order. */
function told(part: number, source = story): string[] {
  const out = leftOut(String(part), source) ?? [];
  return titles(source).filter((title) => !out.some((pattern) => pattern.test(full(title))));
}

/**
 * A forced click goes where the element was a moment ago: on a window that is still filling in, it lands beside, and
 * nothing says so. Named here with the reason, and nowhere else. A switch without words beside it is pressed by the
 * keyboard: `press("Space")`.
 */
const FORCED = ['getByRole("combobox", { name: "Models to ask" })']; // the chosen models lie over the field

it("clicks as people do: a click waits for what moves, and is never forced (#257)", () => {
  const forced = story.split("\n").filter((line) => line.includes("force: true"));
  expect(forced.filter((line) => !FORCED.some((named) => line.includes(named)))).toEqual([]);
  expect(forced).toHaveLength(FORCED.length);
});

describe("the end-to-end story in parts", () => {
  it("tells every story, and each one once unless it is named", () => {
    const parts = partsOf(story);
    expect(parts.size).toBe(titles(story).length);
    expect(parts.size).toBeGreaterThan(80);
    const several = [...parts].filter(([, p]) => p.length > 1).map(([title]) => title);
    // The four of the beginning, and the two that search needs.
    expect(several).toHaveLength(6);
    for (const [title, p] of parts) expect(p.length, title).toBeGreaterThan(0);
  });

  it("leaves out of a part exactly what another part tells", () => {
    const parts = partsOf(story);
    for (let part = 1; part <= PARTS; part++) {
      const here = [...parts].filter(([, p]) => p.includes(part)).map(([title]) => title);
      expect(told(part)).toEqual(here);
      expect(here.length).toBeGreaterThan(25);
    }
  });

  it("begins every part with an administrator, the tour closed and a model", () => {
    for (let part = 1; part <= PARTS; part++) {
      const first = told(part).filter((title) => partsOf(story).get(title)?.length === PARTS);
      expect(first.map((title) => title.split(":")[0])).toEqual([
        "first run",
        "setup assistant",
        "presence screen",
        "models",
      ]);
    }
  });

  it("keeps together the stories that leave the app in French", () => {
    const last = told(3).slice(-4);
    expect(last.map((title) => title.split(":")[0])).toEqual([
      "settings",
      "accessibility",
      "accessibility",
      "logout then login again",
    ]);
  });

  it("gives search, in its own part, the memory and the request it looks for", () => {
    const second = told(2);
    const search = second.findIndex((title) => title.startsWith("search: Ctrl K"));
    expect(search).toBeGreaterThan(0);
    for (const needed of ["memory: remember", "history: reopen", "files: folders"]) {
      const at = second.findIndex((title) => title.startsWith(needed));
      expect(at, needed).toBeGreaterThanOrEqual(0);
      expect(at, needed).toBeLessThan(search);
    }
  });

  it("tells the whole story when no part is asked for, and refuses a part that does not exist", () => {
    expect(leftOut(undefined)).toBeUndefined();
    expect(leftOut("")).toBeUndefined();
    expect(() => leftOut("0")).toThrow();
    expect(() => leftOut("4")).toThrow();
    expect(() => leftOut("two")).toThrow();
  });

  it("puts a new story in the part it is written in, once", () => {
    const added = story.replace(
      /^test\("health: checks/m,
      'test("a new story: written before health", async () => {});\n\ntest("health: checks',
    );
    expect(partsOf(added).get("a new story: written before health")).toEqual([2]);
    expect(told(2, added)).toContain("a new story: written before health");
    expect(told(1, added)).not.toContain("a new story: written before health");
    expect(told(3, added)).not.toContain("a new story: written before health");
  });

  it("refuses a file where a named story is gone, or where one title ends with another", () => {
    expect(() => partsOf(story.replace('test("health: checks', 'test("health: its checks'))).toThrow(
      /not in the file/,
    );
    expect(() => partsOf(`${story}\ntest("again: logout then login again", async () => {});\n`)).toThrow(
      /ends with the title of another/,
    );
  });
});
