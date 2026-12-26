/** What is typed in a cell of a table, as the value the instance keeps (ADR-0182). */
import assert from "node:assert/strict";
import test from "node:test";
import { instantOf, numberOf, partsOf } from "../src/ui/tables/values.ts";

test("a number is read with a comma, a point or spaces", () => {
  for (const [said, value] of [
    ["1 200,5", 1200.5],
    ["-3", -3],
    [".5", 0.5],
    ["12.", 12],
    ["", null],
    ["12a", undefined],
    ["-", undefined],
  ])
    assert.equal(numberOf(said), value, said);
});

test("a day and an hour are an instant on this phone's clock", () => {
  const instant = instantOf("2027-03-31", "9:05");
  assert.deepEqual(partsOf(instant), { day: "2027-03-31", time: "09:05" });
  assert.deepEqual(partsOf(instantOf("2027-03-31", "")), { day: "2027-03-31", time: "00:00" });
  assert.equal(instantOf("", "09:00"), null);
  for (const wrong of ["25:00", "9:75", "soon"])
    assert.equal(instantOf("2027-03-31", wrong), undefined, wrong);
});
