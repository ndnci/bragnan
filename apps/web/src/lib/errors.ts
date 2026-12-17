import { ApiError } from "@bragnan/sdk";

type Translator = (key: string) => string;

const known = new Set([
  "network",
  "unauthenticated",
  "forbidden",
  "not_found",
  "conflict",
  "rate_limited",
  "validation_failed",
  "payload_too_large",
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

/** Maps field-level validation errors to translated messages keyed by field name. */
export function fieldErrors(err: unknown, t: Translator): Record<string, string> {
  if (!(err instanceof ApiError)) return {};
  return Object.fromEntries(err.fields.map((f) => [f.field, t(`errors.fields.${f.code}`)]));
}
