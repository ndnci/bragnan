import { describe, expect, it } from "vitest";
import { cursorPreloads, cursorImages, pointerScript } from "./pointer";

describe("cursorImages", () => {
  it("serves the pointer from the app's own path, the demo's included", () => {
    expect(cursorImages("")["--cursor-hand"]).toBe('url("/cursors/hand.png") 11 4, pointer');
    expect(cursorImages("/demo")["--cursor-arrow"]).toBe('url("/demo/cursors/arrow.png") 5 3, default');
  });

  it("offers the sharper image to high-density screens, same hot spot", () => {
    expect(cursorImages("/demo")["--cursor-arrow-hd"]).toBe(
      'image-set(url("/demo/cursors/arrow.png") 1x, url("/demo/cursors/arrow@2x.png") 2x) 5 3, default',
    );
  });

  it("preloads every image it names", () => {
    expect(cursorPreloads("/demo")).toEqual([
      {
        href: "/demo/cursors/arrow.png",
        srcSet: "/demo/cursors/arrow.png 1x, /demo/cursors/arrow@2x.png 2x",
      },
      { href: "/demo/cursors/hand.png", srcSet: "/demo/cursors/hand.png 1x, /demo/cursors/hand@2x.png 2x" },
    ]);
  });
});

describe("pointerScript", () => {
  it("chooses before the first paint, from what this device kept", () => {
    const run = (kept: string | null) => {
      const html = { dataset: {} as Record<string, string> };
      const storage = { getItem: () => kept };
      new Function("document", "localStorage", pointerScript)({ documentElement: html }, storage);
      return html.dataset.pointer;
    };
    expect(run(null)).toBe("light");
    expect(run("light")).toBe("light");
    expect(run("system")).toBe("system");
  });
});
