import { afterEach, describe, expect, it, vi } from "vitest";
import { canShow, changed, openSight, SightError, sizeOf } from "./sight";

const grey = (level: number, count = 100) =>
  new Uint8ClampedArray(Array.from({ length: count * 4 }, (_, i) => (i % 4 === 3 ? 255 : level)));

afterEach(() => vi.unstubAllGlobals());

describe("what is shown during a talk", () => {
  it("is sent whole, and never made larger", () => {
    expect(sizeOf(2560, 1440)).toEqual({ width: 1280, height: 720 });
    expect(sizeOf(1080, 1920)).toEqual({ width: 720, height: 1280 });
    expect(sizeOf(640, 480)).toEqual({ width: 640, height: 480 });
  });

  it("is sent again only when it changed", () => {
    expect(changed(null, grey(100))).toBe(true);
    // The grain of a camera is no change.
    expect(changed(grey(100), grey(102))).toBe(false);
    expect(changed(grey(100), grey(120))).toBe(true);
    // One place that changes a lot: something was written there.
    const written = grey(100);
    written.set([255, 255, 255], 40);
    expect(changed(grey(100), written)).toBe(true);
  });

  it("is a screen only where the browser can share one", () => {
    vi.stubGlobal("navigator", { mediaDevices: { getUserMedia: () => undefined } });
    expect([canShow("camera"), canShow("screen")]).toEqual([true, false]);
  });

  it("tells a change of mind from a camera that is refused", async () => {
    const no = () => Promise.reject(new DOMException("no", "NotAllowedError"));
    vi.stubGlobal("navigator", { mediaDevices: { getUserMedia: no, getDisplayMedia: no } });
    expect(await openSight("screen")).toBeNull();
    const refused = await openSight("camera").catch((e: unknown) => e);
    expect(refused).toBeInstanceOf(SightError);
    expect((refused as SightError).reason).toBe("denied");
  });
});
