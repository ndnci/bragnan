import { describe, expect, it } from "vitest";
import { comesBack } from "./effects";

const after = (repeat: string, due: string, today: string) =>
  comesBack(`${due}T00:00:00Z`, repeat, `${today}T09:30:00Z`).slice(0, 10);

/** The same dates as the tests of `crates/tasks/src/repeat.rs`: the demo answers what the server would. */
describe("a task that comes back", () => {
  it.each([
    ["daily", "2027-01-04", "2027-01-04", "2027-01-05"],
    ["weekly", "2027-01-08", "2027-01-04", "2027-01-15"],
    ["daily", "2027-01-04", "2027-01-20", "2027-01-21"],
    ["weekly", "2027-01-04", "2027-01-20", "2027-01-25"],
    ["biweekly", "2027-01-04", "2027-01-19", "2027-02-01"],
    ["weekdays", "2027-01-08", "2027-01-08", "2027-01-11"],
    ["monthly", "2027-01-15", "2027-03-02", "2027-03-15"],
    ["monthly", "2027-12-15", "2027-12-15", "2028-01-15"],
    ["monthly", "2027-01-31", "2027-01-31", "2027-02-28"],
    ["yearly", "2027-05-10", "2027-05-10", "2028-05-10"],
    ["yearly", "2020-05-10", "2027-05-09", "2027-05-10"],
    ["yearly", "2028-02-29", "2028-02-29", "2029-02-28"],
  ])("%s, due %s and done %s, is due again %s", (repeat, due, today, on) => {
    expect(after(repeat, due, today)).toBe(on);
  });

  it("keeps its time", () => {
    const again = comesBack("2027-01-04T16:45:00Z", "weekly", "2027-01-04T18:00:00Z");
    expect(again).toBe("2027-01-11T16:45:00.000Z");
  });
});
