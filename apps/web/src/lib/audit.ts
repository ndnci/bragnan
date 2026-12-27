/**
 * How the audit log reads to a person (ADR-0073): a sentence for each action, a readable fallback
 * for an action this version does not know, and only the details that help, never a raw key.
 */

/** A translator of the `audit` namespace (next-intl's `useTranslations("audit")`). */
export interface AuditTranslate {
  (key: string, values?: Record<string, string | number>): string;
  has(key: string): boolean;
}

/** `auth.api_token.created` → `auth_api_token_created`, its key under `audit.actions`. */
export function actionKey(action: string): string {
  return action.replace(/\./g, "_");
}

/** The sentence for an action; an unknown one is named by its area, or as another action. */
export function actionLabel(t: AuditTranslate, action: string): string {
  const key = `actions.${actionKey(action)}`;
  if (t.has(key)) return t(key);
  const area = `areas.${action.split(".")[0]}`;
  return t.has(area) ? t("otherIn", { area: t(area) }) : t("other");
}

/** The sentence, with what it is about when the server could name it. */
export function entryTitle(t: AuditTranslate, action: string, name?: string | null): string {
  const label = actionLabel(t, action);
  return name ? t("titled", { action: label, name }) : label;
}

type Details = { [key: string]: unknown };

/**
 * The details worth reading, already worded: how many sessions and tokens a deactivation
 * revoked, a role given, a count, a later version, and that a company directory did it. Other details stay out of the screen.
 */
export function detailLines(
  t: AuditTranslate,
  details: Details,
  subject: string | null | undefined,
  roleName: (role: string) => string,
): string[] {
  const out: string[] = [];
  if (subject) out.push(t("details.person", { name: subject }));
  const { revoked, role, count, version, gained, lost, mode, via } = details;
  if (via === "scim" || via === "group") out.push(t("details.directory"));
  if (typeof role === "string") out.push(t("details.role", { role: roleName(role) }));
  if (typeof mode === "string") out.push(t("details.mode", { mode }));
  if (typeof revoked === "number" && revoked > 0) out.push(t("details.revoked", { count: revoked }));
  if (typeof count === "number") out.push(t("details.count", { count }));
  if (typeof gained === "number" && gained > 0) out.push(t("details.gained", { count: gained }));
  if (typeof lost === "number" && lost > 0) out.push(t("details.lost", { count: lost }));
  if (typeof version === "number" && version > 1) out.push(t("details.version", { version }));
  return out;
}
