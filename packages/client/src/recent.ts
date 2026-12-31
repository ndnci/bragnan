import { ApiError } from "@bragnan/sdk";

/**
 * Whether a change was refused because the sign-in is no longer recent. A screen read just after the sign-in was told that
 * no password is needed, and that stops being true while it is open.
 */
export const passwordDue = (error: unknown): boolean =>
  error instanceof ApiError && error.fields.some((f) => f.field === "password" && f.code === "required");

/** What was read says that no password is needed: it is read again once one is ([`passwordDue`]), and the field comes. */
export const saysNoPassword = (data: unknown): boolean =>
  Array.isArray(data)
    ? data.some(saysNoPassword)
    : typeof data === "object" && data !== null && "needs_password" in data && data.needs_password === false;
