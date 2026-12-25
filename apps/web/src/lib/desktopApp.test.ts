import { afterEach, expect, it, vi } from "vitest";
import { inDesktopApp, tellDesktop } from "./desktopApp";

afterEach(() => vi.unstubAllGlobals());

it("says its words to the app that is around it, and nothing anywhere else", () => {
  const assign = vi.fn();
  vi.stubGlobal("window", { location: { assign } });
  expect(inDesktopApp()).toBe(false);
  tellDesktop("heard");
  expect(assign).not.toHaveBeenCalled();
  vi.stubGlobal("window", { location: { assign }, bragnanApp: "a-_b" });
  expect(inDesktopApp()).toBe(true);
  tellDesktop("listens");
  expect(assign).toHaveBeenCalledWith("bragnan://window/listens?s=a-_b");
});
