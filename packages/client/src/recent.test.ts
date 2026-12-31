import { ApiError } from "@bragnan/sdk";
import { expect, test } from "vitest";
import { passwordDue, saysNoPassword } from "./recent";

const refused = (field: string, code: string) =>
  new ApiError(422, {
    title: "One or more fields are invalid.",
    code: "validation_failed",
    fields: [{ field, code }],
  });

test("a password is due when it was not sent, not when it is wrong", () => {
  expect(passwordDue(refused("password", "required"))).toBe(true);
  expect(passwordDue(refused("password", "incorrect"))).toBe(false);
  expect(passwordDue(refused("name", "required"))).toBe(false);
  expect(passwordDue(new Error("network"))).toBe(false);
});

test("what said that no password is needed is found, alone or in a list", () => {
  expect(saysNoPassword({ needs_password: false, has_password: true })).toBe(true);
  expect(saysNoPassword([{ needs_password: true }, { needs_password: false }])).toBe(true);
  expect(saysNoPassword({ needs_password: true })).toBe(false);
  expect(saysNoPassword({ settings: [] })).toBe(false);
  expect(saysNoPassword(undefined)).toBe(false);
});
