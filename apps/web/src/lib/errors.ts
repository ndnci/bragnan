import { refusedByRole as refused } from "@bragnan/client";
import { ApiError } from "@bragnan/sdk";
import { CAPABILITIES } from "./capabilities";
import { CHOICE_FIELD_CODES } from "./modelChoice";

type Translator = ((key: string, values?: Record<string, string | number>) => string) & {
  has?: (key: string) => boolean;
};

/** A refusal by the role of the person (ADR-0096), which names what it does not allow. */
function refusedByRole(err: ApiError, t: Translator): string | null {
  const what = refused(err);
  const capability = what && CAPABILITIES.find((c) => c === what);
  return capability ? t("roles.refused", { capability: t(`roles.capabilities.${capability}.name`) }) : null;
}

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

/** What the screen said of each refusal: all of it, or the fields whose message was drawn. */
const said = new WeakMap<object, Set<string>>();
const ALL = "*";

/** Notes that the screen says a refusal in its own words: nothing says it a second time ([`unsaid`]). */
export function saidHere(err: unknown, field = ALL): void {
  if (typeof err !== "object" || err === null) return;
  const fields = said.get(err) ?? new Set<string>();
  said.set(err, fields.add(field));
}

/** The messages of a refusal, each noted as said once something draws it: one about a field that is not on screen would be
 *  lost otherwise. */
export function drawn(err: unknown, messages: Record<string, string>): Record<string, string> {
  return new Proxy(messages, {
    get(all, field) {
      if (typeof field === "string" && Object.hasOwn(all, field)) saidHere(err, field);
      return Reflect.get(all, field) as string;
    },
  });
}

/** What no part of the screen said of a refusal, for the notification that says it (`Refusals`); null when nothing is left. */
export function unsaid(err: unknown, t: Translator): string | null {
  const fields = typeof err === "object" && err !== null ? said.get(err) : undefined;
  if (fields?.has(ALL)) return null;
  if (err instanceof ApiError && err.fields.length && !refusedByRole(err, t)) {
    const left = err.fields.filter((f) => !fields?.has(f.field)).map((f) => codeMessage(f.code, t));
    return left.length ? [...new Set(left)].join(" ") : null;
  }
  return fields?.size ? null : errorMessage(err, t);
}

/** Translates an API error into a user-facing message using stable error codes. */
export function errorMessage(err: unknown, t: Translator): string {
  saidHere(err);
  if (err instanceof ApiError) {
    const role = refusedByRole(err, t);
    if (role) return role;
    if (err.fields.some((f) => f.code === "at_once")) return t("errors.fields.at_once");
    // A file refused because the storage is full, not because of its own size.
    if (err.fields.some((f) => f.code === "quota")) return t("errors.fields.quota");
    if (err.fields.some((f) => f.code === "no_channel")) return t("errors.fields.no_channel");
    // A model choice refused (ADR-0076): what was refused, and for the kept one that it was removed.
    if (err.fields.some((f) => f.field === "kept_model")) return t("errors.fields.kept_model_cleared");
    const choice = err.fields.find(
      (f) => f.field === "model" && (CHOICE_FIELD_CODES as readonly string[]).includes(f.code),
    );
    if (choice) return t(`errors.fields.${choice.code}`);
    // Refused because of what is going on now: the server says what.
    const why = err.code === "conflict" && err.fields.find((f) => t.has?.(`errors.fields.${f.code}`));
    if (why) return t(`errors.fields.${why.code}`);
    if (err.code === "rate_limited" && err.retryAfter)
      return t("errors.waitMinutes", { minutes: Math.ceil(err.retryAfter / 60) });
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

/** What the code of a refusal says; a newer server may send one this page does not know yet. */
export const codeMessage = (code: string, t: Translator) =>
  t(`errors.fields.${t.has?.(`errors.fields.${code}`) === false ? "invalid" : code}`);

/** Maps field-level validation errors to translated messages keyed by field name. */
export function fieldErrors(err: unknown, t: Translator): Record<string, string> {
  if (!(err instanceof ApiError)) return {};
  const role = refusedByRole(err, t);
  if (role) return drawn(err, { role });
  return drawn(err, Object.fromEntries(err.fields.map((f) => [f.field, codeMessage(f.code, t)])));
}
