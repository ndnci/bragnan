import { describe, expect, it } from "vitest";
import { defaultReminderTime, digestHours, subjectName, subjectPreview, themeOf } from "./subjects";

const t = (key: string) => `[${key}]`;

describe("subjects", () => {
  it("names an automation by itself and a theme by the interface", () => {
    expect(
      subjectName({ key: "automation:0192f0aa-1111-7222-8333-444455556666", name: "PS5 in stock" }, t),
    ).toBe("PS5 in stock");
    expect(subjectName({ key: "automation:0192f0aa-1111-7222-8333-444455556666", name: null }, t)).toBe(
      "[themes.general]",
    );
    expect(subjectName({ key: "reminders" }, t)).toBe("[themes.reminders]");
    expect(subjectName({ key: "something-new" }, t)).toBe("[themes.general]");
    expect(themeOf({ key: "approvals" })).toBe("approvals");
    expect(themeOf({ key: "automation:x" })).toBeNull();
  });

  it("previews the latest message, not the subject's own name again", () => {
    expect(
      subjectPreview({ last_title: "PS5 in stock", last_body: "Back at\n499 EUR." }, "PS5 in stock"),
    ).toBe("Back at 499 EUR.");
    expect(subjectPreview({ last_title: "Call the bank", last_body: null }, "Reminders")).toBe(
      "Call the bank",
    );
    expect(subjectPreview({ last_title: "Task done", last_body: "Details" }, "Tasks")).toBe("Task done");
    expect(subjectPreview({}, "Other")).toBe("");
  });

  it("offers every hour for the digest", () => {
    const hours = digestHours();
    expect(hours).toHaveLength(24);
    expect(hours[8]).toEqual({ value: "8", label: "08:00" });
  });

  it("starts a new reminder tomorrow morning, across months and years", () => {
    expect(defaultReminderTime("2027-07-01")).toBe("2027-07-02T09:00");
    expect(defaultReminderTime("2027-02-28")).toBe("2027-03-01T09:00");
    expect(defaultReminderTime("2027-12-31")).toBe("2028-01-01T09:00");
  });
});
