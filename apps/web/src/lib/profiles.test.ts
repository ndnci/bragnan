import { describe, expect, it } from "vitest";
import { PROFILE_ICONS, profileOf, PROFILES } from "./profiles";

describe("model profiles", () => {
  it("each has its own icon", () => {
    expect(new Set(PROFILES.map((p) => PROFILE_ICONS[p])).size).toBe(PROFILES.length);
  });

  it("a name nobody knows is the balanced one, as on the server", () => {
    expect(profileOf("performance")).toBe("performance");
    expect(profileOf("free")).toBe("balanced");
    expect(profileOf(undefined)).toBe("balanced");
  });
});
