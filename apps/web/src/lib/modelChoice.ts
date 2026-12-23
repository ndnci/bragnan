import { modelsFor } from "./modelUses";
import type { OptionGroup } from "./options";

/** What the server refuses of a chosen model (ADR-0076), and the names an administrator is offered. */

/** Run errors that come from a chosen model: the person may choose another or use their settings. */
export const CHOICE_RUN_ERRORS = ["chosen_model_unusable", "kept_model_cleared"] as const;

/** Codes the server gives a refused choice (field `model` or `kept_model`). */
export const CHOICE_FIELD_CODES = [
  "model_choice_off",
  "model_not_allowed",
  "model_unavailable",
  "model_unknown",
] as const;

/** A provider as the administrator's list of models reads it. */
export type ListedProvider = {
  label: string;
  kind: string;
  default_model?: string | null;
  models?: readonly { id: string; uses?: readonly string[] }[] | null;
};

/**
 * The models that answer to suggest for an allow-list, grouped by the provider that offers them. The list
 * holds model names, so a name offered by two providers is suggested once, under the first.
 */
export function modelSuggestions(
  providers: readonly ListedProvider[],
  name: (p: { label: string; kind: string }) => string,
): OptionGroup[] {
  const seen = new Set<string>();
  const groups: { group: string; items: string[] }[] = [];
  for (const p of providers) {
    const ids = modelsFor(p, "chat").map((id) => id.trim());
    const items = [...new Set(ids.filter((id) => id && !seen.has(id)))].sort();
    items.forEach((id) => seen.add(id));
    if (items.length === 0) continue;
    const group = name(p);
    const same = groups.find((g) => g.group === group);
    if (same) same.items.push(...items);
    else groups.push({ group, items });
  }
  return groups.map((g) => ({ ...g, items: g.items.map((id) => ({ value: id, label: id })) }));
}
