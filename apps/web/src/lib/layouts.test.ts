// Sample text in another language, on purpose. cspell:ignore Présence
import { describe, expect, it } from "vitest";
import en from "../../../../packages/i18n/messages/en.json";
import {
  arrangement,
  findLayouts,
  FRAME,
  layoutOf,
  LAYOUTS,
  traitsOf,
  withSphere,
  type Layout,
} from "./layouts";

const layout = (id: string, flow: string, sphere: boolean): Layout => ({
  id,
  flow,
  sphere,
  list: "beside",
  split: "none",
  zones: [],
});
const some = [layout("a", "one", true), layout("b", "thread", true), layout("c", "thread", false)];
const text = (l: Layout) => ({ a: "Présence", b: "Thread with a sphere", c: "Thread, wide" })[l.id]!;
const ids = (found: Layout[]) => found.map((l) => l.id).join("");

describe("the arrangements of the home screen", () => {
  it("follows the instance until one is chosen", () => {
    expect(layoutOf("instance", "presence-thread").id).toBe("presence-thread");
    expect(layoutOf("presence", "presence-thread").id).toBe("presence");
    expect(layoutOf(undefined, undefined).id).toBe("presence");
    expect(layoutOf("from-a-later-version", "presence-thread").id).toBe("presence");
  });

  it("finds them by words and by traits", () => {
    expect(ids(findLayouts(some, "", [], text))).toBe("abc");
    expect(ids(findLayouts(some, "presence", [], text))).toBe("a");
    expect(ids(findLayouts(some, "wide thread", [], text))).toBe("c");
    expect(ids(findLayouts(some, "", ["thread"], text))).toBe("bc");
    expect(ids(findLayouts(some, "", ["one", "thread"], text))).toBe("abc");
    expect(ids(findLayouts(some, "", ["thread", "sphere"], text))).toBe("b");
  });

  it("offers no filter that would change nothing", () => {
    expect(traitsOf(some)).toEqual(["one", "thread", "sphere", "noSphere"]);
    expect(traitsOf(some.slice(0, 2))).toEqual(["one", "thread"]);
  });

  it("puts side by side only what has the room for it", () => {
    const of = (id: string) => LAYOUTS.find((l) => l.id === id)!;
    const wide = { wide: true, request: true, menu: false };
    expect(arrangement(of("presence"), wide)).toEqual({
      threaded: false,
      apart: false,
      aside: false,
      listed: true,
    });
    expect(arrangement(of("presence-wide"), wide).aside).toBe(true);
    expect(arrangement(of("presence-wide"), { ...wide, menu: true }).aside).toBe(false);
    expect(arrangement(of("workbench"), wide).apart).toBe(true);
    expect(arrangement(of("workbench-flow"), { ...wide, request: false }).apart).toBe(false);
    // On a narrow screen: the thread alone, the requests behind their button.
    expect(arrangement(of("workbench"), { ...wide, wide: false })).toMatchObject({
      threaded: true,
      apart: false,
      listed: false,
    });
    expect(arrangement(of("focus"), wide).listed).toBe(false);
  });

  it("has the sphere as the person says, or as it is arranged", () => {
    const [presence, classic] = ["presence", "classic"].map((id) => LAYOUTS.find((l) => l.id === id)!);
    expect([withSphere(presence!, "layout"), withSphere(classic!, "layout")]).toEqual([true, false]);
    expect([withSphere(presence!, "off"), withSphere(classic!, "on")]).toEqual([false, true]);
  });

  it("has a name, a sentence and a drawing for each, and its words for administrators", () => {
    const { names, hints } = en.settings.layout;
    const values: Record<string, string> = en.options.units.home_layout;
    for (const { id, zones } of LAYOUTS) {
      expect(names).toHaveProperty([id]);
      expect(hints).toHaveProperty([id]);
      expect(values).toHaveProperty([`value_${id}`]);
      expect(zones.map((z) => z.kind)).toContain("box");
      for (const { at } of zones) {
        expect(at).toHaveLength(4);
        expect(at[0]! + at[2]!).toBeLessThanOrEqual(FRAME.width);
        expect(at[1]! + at[3]!).toBeLessThanOrEqual(FRAME.height);
      }
    }
    expect(Object.keys(names)).toHaveLength(LAYOUTS.length);
  });
});
