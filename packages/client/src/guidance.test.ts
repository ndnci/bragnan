import { describe, expect, it } from "vitest";
import limits from "../../../contracts/limits.json";
import { MOST_FILES, MOST_WORDS } from "./guidance";

describe("instructions of a topic", () => {
  it("stops where the server does", () => {
    expect(MOST_WORDS).toBe(limits.guidanceWords.value);
    expect(MOST_FILES).toBe(limits.guidanceFiles.value);
  });
});
