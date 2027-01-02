import { expect, test } from "vitest";
import cases from "../../../contracts/turns.json";
import { turnAfter } from "./turns";

test.each(cases.acts)("$says", (c) => {
  const config = {
    items: c.people.map((id) => ({ id, text: id })),
    every: c.every,
    each: c.each,
    turn: c.turn,
  };
  expect(turnAfter(config, c.act, c.today, "with" in c ? c.with : undefined)).toEqual(c.after);
});
