// Words of other languages, on purpose. cspell:ignore istanbul İstanbul été
import { expect, it } from "vitest";
import { capital } from "./capital";

it("starts a title as its language does", () => {
  expect(capital("été", "fr")).toBe("Été");
  expect(capital("istanbul", "tr")).toBe("İstanbul");
  expect(capital("ხვალ", "ka")).toBe("ხვალ"); // cspell:disable-line
  expect(capital("")).toBe("");
});
