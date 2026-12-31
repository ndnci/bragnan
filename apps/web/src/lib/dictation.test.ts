import { expect, it } from "vitest";
import { recognitionFalters } from "./dictation";

const WEBKIT = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
const iPhone = (system: string, browser: string) =>
  `Mozilla/5.0 (iPhone; CPU iPhone OS ${system} like Mac OS X) ${WEBKIT} ${browser} Mobile/15E148 Safari/604.1`;
const MAC = `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${WEBKIT} Version/27.2 Safari/605.1.15`;

it("does not count on the recognition of an iPhone or an iPad since iOS 27", () => {
  // Safari and the app of the home screen, which name an old system; Chrome, which names the real one.
  expect(recognitionFalters({ userAgent: iPhone("18_7", "Version/27.2"), maxTouchPoints: 5 })).toBe(true);
  expect(recognitionFalters({ userAgent: iPhone("27_2_1", "CriOS/159.0.8154.57") })).toBe(true);
  expect(recognitionFalters({ userAgent: MAC, maxTouchPoints: 5 })).toBe(true);
});

it("counts on it everywhere else", () => {
  expect(recognitionFalters({ userAgent: iPhone("18_7", "Version/26.6") })).toBe(false);
  expect(recognitionFalters({ userAgent: iPhone("26_6", "CriOS/150.0.0.0") })).toBe(false);
  expect(recognitionFalters({ userAgent: MAC, maxTouchPoints: 0 })).toBe(false);
  expect(
    recognitionFalters({
      userAgent:
        "Mozilla/5.0 (Linux; Android 16; Pixel 10) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36",
      maxTouchPoints: 5,
    }),
  ).toBe(false);
});
