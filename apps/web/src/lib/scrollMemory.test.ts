import { beforeEach, describe, expect, it } from "vitest";
import { forgetPositions, keepPosition, positionOf } from "./scrollMemory";

// How a panel goes back to a position is checked in a browser (apps/web/demo-e2e).
describe("where each page was scrolled to", () => {
  beforeEach(forgetPositions);

  it("is its own, and the top for a page never opened", () => {
    keepPosition("account/notifications", 320.4);
    expect(positionOf("account/notifications")).toBe(320);
    expect(positionOf("account/mail")).toBe(0);
    keepPosition("account/notifications", 0);
    expect(positionOf("account/notifications")).toBe(0);
  });

  it("forgets the pages left the longest ago, and everything on signing out", () => {
    for (let i = 0; i < 201; i++) keepPosition(`files/all/${i}`, 10 + i);
    expect(positionOf("files/all/0")).toBe(0);
    expect(positionOf("files/all/1")).toBe(11);
    forgetPositions();
    expect(positionOf("files/all/200")).toBe(0);
  });
});
