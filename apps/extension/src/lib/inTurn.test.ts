import { expect, test } from "vitest";
import { inTurn } from "./inTurn";

test("the last choice arrives last, however slow the one before it is", async () => {
  const turn = inTurn();
  const arrived: string[] = [];
  let chosen = "asks here";
  const tell = (ms: number) =>
    turn(async () => {
      const said = chosen;
      await new Promise((r) => setTimeout(r, ms));
      arrived.push(said);
    });
  const slow = tell(30);
  await Promise.resolve();
  await Promise.resolve();
  chosen = "asks in Bragnan";
  await Promise.all([slow, tell(0)]);
  expect(arrived).toEqual(["asks here", "asks in Bragnan"]);
});

test("one that fails says so, and those after it still run", async () => {
  const turn = inTurn();
  const lost = turn(() => Promise.reject(new Error("offline")));
  const kept = turn(() => Promise.resolve("told"));
  await expect(lost).rejects.toThrow("offline");
  await expect(kept).resolves.toBe("told");
});
