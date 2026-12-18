import { describe, expect, it } from "vitest";
import { cursorImages } from "./pointerLight";

describe("cursorImages", () => {
  it("serves the pointer from the app's own path, the demo's included", () => {
    expect(cursorImages("")["--cursor-hand"]).toBe('url("/cursors/hand.svg") 11 4, pointer');
    expect(cursorImages("/demo")["--cursor-arrow"]).toBe('url("/demo/cursors/arrow.svg") 5 3, default');
  });
});
