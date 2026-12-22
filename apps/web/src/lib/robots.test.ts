import { describe, expect, it } from "vitest";
import { drawnCurve, ROBOT_MINUTES, USUAL_MINUTES } from "./robots";

describe("robots", () => {
  it("offers the usual time among the others", () => {
    expect(ROBOT_MINUTES).toContain(USUAL_MINUTES);
  });

  it("draws the curve from the start to the best", () => {
    const drawn = drawnCurve([
      [10, 1],
      [20, 5],
    ]);
    expect(drawn.points).toEqual([
      [0.5, 0.8],
      [1, 0],
    ]);
    expect([drawn.low, drawn.high, drawn.seconds]).toEqual([0, 5, 20]);
  });

  it("keeps going below zero, and draws nothing from nothing", () => {
    expect(drawnCurve([[5, -2]]).points).toEqual([[1, 1]]);
    expect(drawnCurve([[0, 0]]).points).toEqual([[0, 1]]);
    expect(drawnCurve([[1], [Number.NaN, 2]]).points).toEqual([]);
  });
});
