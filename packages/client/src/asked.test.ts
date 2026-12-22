import { expect, it } from "vitest";
import { whatIsAsked } from "./asked";

it("leaves out the name of the action, and nothing else", () => {
  expect(whatIsAsked("Delete a task", "Delete a task: Renew the passport")).toBe("Renew the passport");
  expect(whatIsAsked("Send an email", "Send an email:\nto: ada@example.test")).toBe("to: ada@example.test");
  expect(whatIsAsked("Open a page", "https://example.org/a: b")).toBe("https://example.org/a: b");
  expect(whatIsAsked("Run the backup", "Run the backup")).toBe("");
});
