import { expect, it } from "vitest";
import { isMissing } from "./NotLoaded";

it("tells a screen that did not come from one that is wrong", () => {
  expect(isMissing(new Error("Failed to load chunk /_next/static/chunks/2go.js from module 3"))).toBe(true);
  expect(isMissing(Object.assign(new Error("x"), { name: "ChunkLoadError" }))).toBe(true);
  expect(isMissing(new TypeError("Cannot read properties of undefined"))).toBe(false);
});
