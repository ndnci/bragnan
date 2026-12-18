import { ApiError } from "@bragnan/sdk";

type Translator = ((key: string) => string) & { has?: (key: string) => boolean };

const known = new Set([
  "network",
  "unauthenticated",
  "forbidden",
  "not_found",
  "conflict",
  "rate_limited",
  "validation_failed",
  "payload_too_large",
  // The static demo (ADR-0047) has no recording of this read.
  "demo",
]);

/** Translates an API error into a user-facing message using stable error codes. */
export function errorMessage(err: unknown, t: Translator): string {
  if (err instanceof ApiError) {
    // A file refused because the storage is full, not because of its own size.
    if (err.fields.some((f) => f.code === "quota")) return t("errors.fields.quota");
    if (err.fields.some((f) => f.code === "no_channel")) return t("errors.fields.no_channel");
    return t(`errors.${known.has(err.code) ? err.code : "generic"}`);
  }
  return t("errors.generic");
}

/**
 * Whether a failed read is worth asking again: not when the server answered that the request
 * itself is wrong (4xx), except a timeout or too many requests. Three tries took seven seconds of
 * skeleton before showing an error that a second try could not change.
 */
export function shouldRetry(failures: number, err: unknown): boolean {
  if (failures >= 3) return false;
  if (!(err instanceof ApiError)) return true;
  return !(err.status >= 400 && err.status < 500 && err.status !== 408 && err.status !== 429);
}

/** Maps field-level validation errors to translated messages keyed by field name. */
export function fieldErrors(err: unknown, t: Translator): Record<string, string> {
  if (!(err instanceof ApiError)) return {};
  // A newer server may send a code this page does not know yet.
  const message = (code: string) =>
    t(`errors.fields.${t.has?.(`errors.fields.${code}`) === false ? "invalid" : code}`);
  return Object.fromEntries(err.fields.map((f) => [f.field, message(f.code)]));
}
