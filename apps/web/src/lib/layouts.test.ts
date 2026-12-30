// Sample text in another language, on purpose. cspell:ignore Présence
import { describe, expect, it } from "vitest";
import en from "../../../../packages/i18n/messages/en.json";
import {
  arrangement,
  findLayouts,
  FRAME,
  layoutOf,
  LAYOUTS,
  MADE,
  madeOf,
  madeText,
  PHONE_FRAME,
  phoneLayoutOf,
  phoneMade,
  PHONES,
  pictureOf,
  SAME,
  traitsOf,
  withSphere,
  zonesOf,
  type Layout,
  type Made,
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
    // One this app does not know, or that was deleted: as if none were chosen.
    expect(layoutOf("from-a-later-version", "presence-thread").id).toBe("presence-thread");
  });

  it("on a phone, follows the wide screen until another one is chosen for it", () => {
    const same = Object.fromEntries(LAYOUTS.map((l) => [l.id, phoneLayoutOf(SAME, l).id]));
    expect(same).toEqual({
      presence: "presence",
      "presence-thread": "presence-thread",
      "presence-wide": "presence",
      classic: "classic",
      workbench: "classic",
      focus: "focus",
    });
    const workbench = LAYOUTS.find((l) => l.id === "workbench")!;
    expect(phoneLayoutOf("focus", workbench).id).toBe("focus");
    expect(phoneLayoutOf("from-a-later-version", workbench).id).toBe("classic");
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
    expect(arrangement(of("workbench"), { ...wide, request: false }).apart).toBe(false);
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
    const drawn = ({ zones }: Layout, { width, height }: { width: number; height: number }) => {
      expect(zones.map((z) => z.kind)).toContain("box");
      for (const { at } of zones) {
        expect(at).toHaveLength(4);
        expect(at[0]! + at[2]!).toBeLessThanOrEqual(width);
        expect(at[1]! + at[3]!).toBeLessThanOrEqual(height);
      }
    };
    for (const layout of LAYOUTS) {
      expect(names).toHaveProperty([layout.id]);
      expect(hints).toHaveProperty([layout.id]);
      expect(values).toHaveProperty([`value_${layout.id}`]);
      drawn(layout, FRAME);
    }
    const { phone } = en.settings.layout;
    for (const layout of PHONES) drawn(layout, PHONE_FRAME);
    expect(Object.keys(phone.names)).toEqual(PHONES.map((l) => l.id));
    expect(Object.keys(phone.hints)).toEqual(PHONES.map((l) => l.id));
    expect(Object.keys(names)).toHaveLength(LAYOUTS.length);
  });
});

describe("arrangements people make", () => {
  const own = [{ id: "1", name: "Evening", settings: madeText({ list: "right", flow: "thread" }) }];
  it("always writes the same settings the same way", () => {
    expect(madeText({})).toMatch(/^flow=one,list=beside,sphere=above,/);
    expect(madeText({ flow: "thread", fit: "whole" })).toBe(madeText({ flow: "thread" }));
    expect(madeText({ answer: "side" })).toBe(madeText({ answer: "side", flow: "thread" }));
    expect(madeText(madeOf("list=nowhere,flow=thread,later=yes"))).toBe(madeText({ flow: "thread" }));
  });
  it("puts on screen the one that was chosen, or the one of the instance once it is gone", () => {
    const shown = layoutOf("own:1", "classic", own);
    expect(shown).toMatchObject({
      name: "Evening",
      flow: "thread",
      list: "column",
      split: "none",
      sphere: true,
    });
    expect(layoutOf("own:2", "classic", own).id).toBe("classic");
    expect(layoutOf("instance", `made:${own[0]!.settings}`).made).toEqual(shown.made);
    // The sphere is as it says, whatever was said of the others.
    expect([withSphere(shown, "off"), withSphere(layoutOf("instance", "made:sphere=none"), "on")]).toEqual([
      true,
      false,
    ]);
  });
  it("keeps on a phone what means something there", () => {
    const wide = layoutOf("instance", "made:sphere=side,width=full,text=large,list=left");
    const small = phoneLayoutOf(SAME, wide);
    expect(small).toMatchObject({ list: "button", split: "none" });
    expect(small.made).toMatchObject({ sphere: "above", width: "usual", text: "large", list: "beside" });
    expect(phoneLayoutOf("own:1", wide, own).name).toBe("Evening");
    expect(phoneLayoutOf("focus", wide).id).toBe("focus");
  });
  it("draws every one inside its frame, with nothing over the message box", () => {
    const some = MADE.filter(({ id }) => !["colour", "sky", "text", "density", "swipe"].includes(id));
    let all: Made[] = [{}];
    for (const { id, values } of some) all = all.flatMap((m) => values.map((v) => ({ ...m, [id]: v })));
    for (const made of new Set(all.map(madeText)))
      for (const phone of [false, true])
        for (const rest of [false, true]) {
          const { width, height } = phone ? PHONE_FRAME : FRAME;
          const zones = zonesOf(phone ? phoneMade(madeOf(made)) : madeOf(made), { phone, rest });
          const [, top] = zones.find((z) => z.kind === "box")!.at as [number, number];
          for (const { kind, at } of zones) {
            const [x, y, w, h] = at as [number, number, number, number];
            const what = `${made} ${kind} ${phone ? "phone" : "wide"} ${rest ? "rest" : "talk"}`;
            expect(Math.min(x, y, w, h), what).toBeGreaterThanOrEqual(0);
            expect(x + w, what).toBeLessThanOrEqual(width + 0.1);
            expect(y + h, what).toBeLessThanOrEqual(height + 0.1);
            if (
              ["question", "greeting"].includes(kind) ||
              (kind === "answer" && !made.includes("answer=side"))
            )
              expect(y + h, what).toBeLessThanOrEqual(top);
          }
        }
  });
  it("has words for every setting and every value", () => {
    const { settings, values, sample } = en.settings.layout.make;
    for (const { id, values: all } of MADE) {
      expect(settings).toHaveProperty([id, "label"]);
      expect(settings).toHaveProperty([id, "help"]);
      if (id !== "colour") expect(Object.keys((values as Record<string, object>)[id]!)).toEqual(all);
    }
    expect(Object.keys(sample).length).toBeGreaterThan(5);
  });
});

describe("pictures of the arrangements", () => {
  const taken = new Set(["classic", "phone-focus"]);
  it("one that was taken has its address, in both themes", () => {
    expect(pictureOf("classic", false, "dark", taken)).toBe("/layouts/classic-dark.webp");
    expect(pictureOf("focus", true, "light", taken)).toBe("/layouts/phone-focus-light.webp");
  });
  it("one that was not is drawn", () => {
    expect(pictureOf("focus", false, "light", taken)).toBeUndefined();
    expect(pictureOf("classic", true, "light", taken)).toBeUndefined();
    expect(pictureOf("classic", false, "light", new Set())).toBeUndefined();
  });
});
