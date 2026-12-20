import { describe, expect, it } from "vitest";
import { keepNote, startsSmall } from "./demoNote";

function place({ framed = false, phone = false } = {}) {
  const kept = new Map<string, string>();
  const self = {} as Window;
  return {
    self,
    top: framed ? ({} as Window) : self,
    matchMedia: () => ({ matches: phone }) as MediaQueryList,
    sessionStorage: {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => void kept.set(k, v),
    } as Storage,
  } as unknown as Parameters<typeof startsSmall>[0] & object;
}

describe("the demo's note", () => {
  it("is open on its own page, small in a frame and on a phone", () => {
    expect(startsSmall(place())).toBe(false);
    expect(startsSmall(place({ framed: true }))).toBe(true);
    expect(startsSmall(place({ phone: true }))).toBe(true);
  });

  it("stays as the visitor left it", () => {
    const framed = place({ framed: true });
    keepNote(false, framed);
    expect(startsSmall(framed)).toBe(false);
    const page = place();
    keepNote(true, page);
    expect(startsSmall(page)).toBe(true);
  });
});
