import { modelsFor } from "./modelUses";
import type { OptionGroup } from "./options";

/**
 * Choosing a model per message (ADR-0076): what the composer's picker lists, and what its chip
 * says. The server decides who may choose; this only presents its answer.
 */

export interface ChoosableModel {
  provider_id: string;
  provider_label: string;
  provider_kind: string;
  shared: boolean;
  model: string;
}

/** A model picked for the next message only, kept in the page until it is sent. */
export interface NextModel {
  provider_id: string;
  provider_label: string;
  model: string;
}

export interface KeptChoice {
  provider_id: string;
  provider_label?: string | null;
  model: string;
  refused?: string | null;
  refused_here_only: boolean;
}

export interface ProviderGroup {
  provider_id: string;
  kind: string;
  label: string;
  models: ChoosableModel[];
}

/** The models matching `query` (model or provider, any case), grouped by provider in order. */
export function groupModels(
  models: readonly ChoosableModel[],
  query: string,
  name: (m: ChoosableModel) => string = (m) => m.provider_label,
): ProviderGroup[] {
  const q = query.trim().toLowerCase();
  const groups: ProviderGroup[] = [];
  for (const m of models) {
    const label = name(m);
    if (q && !m.model.toLowerCase().includes(q) && !label.toLowerCase().includes(q)) continue;
    let g = groups.find((x) => x.provider_id === m.provider_id);
    if (!g) {
      g = { provider_id: m.provider_id, kind: m.provider_kind, label, models: [] };
      groups.push(g);
    }
    g.models.push(m);
  }
  return groups;
}

/** The key of one model in the picker (a provider may offer the same model name as another). */
export function modelKey(m: { provider_id: string; model: string }): string {
  return `${m.provider_id}\u0000${m.model}`;
}

/** What the chip shows: the model for the next message wins over the kept one. */
export type Active =
  | { kind: "next"; model: string; provider: string }
  | { kind: "kept"; model: string; provider: string; refused: string | null; hereOnly: boolean }
  | null;

export function activeChoice(next: NextModel | null, kept: KeptChoice | null | undefined): Active {
  if (next) return { kind: "next", model: next.model, provider: next.provider_label };
  if (kept)
    return {
      kind: "kept",
      model: kept.model,
      provider: kept.provider_label ?? "",
      refused: kept.refused ?? null,
      hereOnly: kept.refused_here_only,
    };
  return null;
}

/** The model the picker marks as current: the next message's, else the kept one. */
export function currentKey(next: NextModel | null, kept: KeptChoice | null | undefined): string | null {
  const c = next ?? kept;
  return c ? modelKey(c) : null;
}

/** The choice for the next message is dropped when it can no longer be chosen here. */
export function stillChoosable(next: NextModel | null, models: readonly ChoosableModel[] | undefined) {
  if (!next || !models) return next;
  return models.some((m) => modelKey(m) === modelKey(next)) ? next : null;
}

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
