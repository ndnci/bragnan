import { ApiError } from "@bragnan/sdk";
import { expect, it } from "vitest";
import { refusedByRole } from "./role";

const refusal = (status: number, fields: { field: string; code: string; message: string }[]) =>
  new ApiError(status, { status, code: "forbidden", title: "Forbidden", fields });

it("names what the role does not allow, and nothing for another failure", () => {
  const role = { field: "role", code: "ask", message: "Your role does not allow this." };
  expect(refusedByRole(refusal(403, [role]))).toBe("ask");
  expect(refusedByRole(refusal(403, []))).toBeNull();
  expect(refusedByRole(refusal(422, [role]))).toBeNull();
  expect(refusedByRole(new TypeError("network"))).toBeNull();
  expect(refusedByRole(undefined)).toBeNull();
});
