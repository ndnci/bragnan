import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { FIRST_REMINDER, REMINDER_COUNTS, reminderTimes } from "./reminderTimes";

describe("when something that waits is said again", () => {
  it("comes later and later, within a week", () => {
    expect(reminderTimes(60, 4)).toEqual([60, 240, 1440, 4320]);
    expect(reminderTimes(15, 2)).toEqual([15, 60]);
    expect(reminderTimes(240, 4)).toEqual([240, 960, 5760, 10080]);
  });

  it("is the rule of the server", () => {
    const rust = readFileSync(join(process.cwd(), "../../crates/notify/src/reminders.rs"), "utf8");
    expect(rust).toContain(`pub const FIRST: [i16; 5] = [${FIRST_REMINDER.join(", ")}];`);
    expect(rust).toContain(`pub const MOST: i16 = ${REMINDER_COUNTS.at(-1)};`);
    expect(rust).toContain("const AFTER: [i32; 4] = [1, 4, 24, 72];");
    expect(rust).toContain("Duration::days(7)");
  });
});
