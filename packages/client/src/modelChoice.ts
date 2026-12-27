/**
 * Choosing a model per message (ADR-0076): what the composer's picker lists, and what its chip
 * says. The server decides who may choose; this only presents its answer.
 */

/** Models that answer one message at once, besides the one that did (ADR-0200): `contracts/limits.json` says where the server has it. */
export const MOST_COMPARED = 3;

export interface ChoosableModel {
  provider_id: string;
  provider_label: string;
  provider_kind: string;
  shared: boolean;
  model: string;
  /** Whether it reads pictures; null when its provider does not say. */
  sees?: boolean | null;
  /** The day its service stops it (`2027-02-10`), when the service says it. */
  ends?: string | null;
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
  name: (m: ChoosableModel) => string = (m) => m.provider_label,
): ProviderGroup[] {
  const groups: ProviderGroup[] = [];
  for (const m of models) {
    const label = name(m);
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
