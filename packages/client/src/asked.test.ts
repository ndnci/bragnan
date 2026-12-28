import { expect, it } from "vitest";
import { longerAbout, readService, whatIsAsked } from "./asked";

it("leaves out the name of the action, and nothing else", () => {
  expect(whatIsAsked("Delete a task", "Delete a task: Renew the passport")).toBe("Renew the passport");
  expect(whatIsAsked("Send an email", "Send an email:\nto: ada@example.test")).toBe("to: ada@example.test");
  expect(whatIsAsked("Open a page", "https://example.org/a: b")).toBe("https://example.org/a: b");
  expect(whatIsAsked("Run the backup", "Run the backup")).toBe("");
});

it("reads which connected service an action goes to", () => {
  expect(readService({ name: "Shop", always: true })).toEqual({ name: "Shop", always: true });
  // Said by an older server, or not at all: never more than what is written.
  expect(readService({ name: "Shop" })).toEqual({ name: "Shop", always: false });
  for (const nothing of [null, undefined, {}, { name: "" }, { always: true }])
    expect(readService(nothing)).toBeNull();
});

it("says what an answer that counts for longer is about", () => {
  expect(longerAbout("unknown_address")).toBe("anyAddress");
  expect(longerAbout("second_opinion")).toBe("noDoubt");
  expect(longerAbout("outside_content")).toBe("sameAction");
  expect(longerAbout(null)).toBe("sameAction");
});
