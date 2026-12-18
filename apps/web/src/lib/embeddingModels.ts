/**
 * What the memory search settings show about the models that run on this server (ADR-0062):
 * the logic, kept apart from the screen so that it can be tested.
 */

export type ModelState = "available" | "waiting" | "downloading" | "failed" | "installed";

export type LocalModelView = {
  id: string;
  tier?: string | null;
  size: number;
  state: string;
  received: number;
  in_use: boolean;
};

export type EmbeddingsView = {
  mode: string;
  model?: string | null;
  local: { engine: string; takes_next: boolean; models: LocalModelView[] };
  state: { model?: string | null; active?: string | null };
};

/** A model on its way: the server works on it, the page follows it. */
export const isBusy = (m: LocalModelView) => m.state === "waiting" || m.state === "downloading";

/** How much of a model has arrived, from 0 to 100; nothing while it has not started. */
export function percent(m: LocalModelView): number | null {
  if (!isBusy(m) || m.size <= 0) return null;
  return Math.min(100, Math.floor((m.received / m.size) * 100));
}

/** Search has a new model and indexes the texts again: search switches once it is done. */
export const reindexing = (v: EmbeddingsView) => !!v.state.model && v.state.active !== v.state.model;

/** How often the page asks again: often while a model downloads, slowly while texts are indexed. */
export function pollEvery(v: EmbeddingsView | undefined): number | false {
  if (!v) return false;
  if (v.local.models.some(isBusy)) return 2000;
  if (reindexing(v)) return 5000;
  return false;
}

/** The tab the page opens on: the current choice, or this server when nothing is chosen yet. */
export function firstTab(v: EmbeddingsView): "local" | "provider" | "off" {
  if (v.mode === "provider") return "provider";
  if (v.mode === "local") return "local";
  return v.state.model ? "off" : "local";
}

/** Why a model cannot be removed now, or null when it can. */
export function removeBlocked(m: LocalModelView): "in_use" | "installing" | null {
  if (m.in_use) return "in_use";
  if (isBusy(m)) return "installing";
  return null;
}

/** Why a model cannot be installed on this server, or null. The worker may come back: not a reason. */
export function installBlocked(v: EmbeddingsView): "build" | "library" | null {
  const e = v.local.engine;
  return e === "build" || e === "library" ? e : null;
}

/** The catalog's recommended model first, then the others in the catalog's order. */
export function ordered<T extends LocalModelView>(models: T[]): T[] {
  return [...models].sort((a, b) => Number(b.tier === "recommended") - Number(a.tier === "recommended"));
}

/** The host a model comes from, as the confirmation names it. */
export function hostOf(source: string | null | undefined): string {
  if (!source) return "";
  try {
    return new URL(source).host;
  } catch {
    return source;
  }
}

/** The model a stored id names (`local:multilingual-e5-small@614241f622f5`), by its catalog name. */
export function modelName(id: string, models: { id: string; name: string }[]): string {
  const local = /^local:([^@]+)(@.*)?$/.exec(id)?.[1];
  return models.find((m) => m.id === (local ?? id))?.name ?? id;
}
