import { describe, expect, it } from "vitest";
import { takeFragment } from "./fragment";

describe("takeFragment", () => {
  it("reads an outcome once, even when the same fragment comes back", () => {
    const at = { hash: "#github=connected&section=github", pathname: "/" };
    expect(takeFragment("github", at)?.get("section")).toBe("github");
    expect(takeFragment("github", at)).toBeNull();
    expect(takeFragment("oauth", { hash: "#github=x", pathname: "/" })).toBeNull();
    expect(takeFragment("oauth", { hash: "#oauth=failed&section=mcp", pathname: "/" })?.get("oauth")).toBe(
      "failed",
    );
  });
});
