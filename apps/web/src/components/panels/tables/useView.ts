"use client";

import { useState } from "react";
import type { Look } from "@/lib/tableLooks";
import { EVERYTHING, type Field, type View, type ViewConfig } from "@/lib/tables";

/** What the server gave of a view, with what an older version of the app may have left out. */
export const configOf = (view: View | undefined): ViewConfig => ({
  ...EVERYTHING,
  ...view?.config,
  filter: { ...EVERYTHING.filter, ...view?.config.filter },
});

/** A view as it is looked at now: changes stay here until they are saved for good. */
export function useView(view: View | undefined) {
  const [state, setState] = useState<{ from: string; config: ViewConfig | null; kind: Look | null }>({
    from: view?.id ?? "",
    config: null,
    kind: null,
  });
  // Another view was opened: what was changed in the last one is not carried to it.
  if (state.from !== (view?.id ?? "")) setState({ from: view?.id ?? "", config: null, kind: null });
  const saved = configOf(view);
  const config = state.config ?? saved;
  const savedKind = view?.kind ?? "grid";
  const kind = state.kind ?? savedKind;
  return {
    config,
    kind,
    changed:
      kind !== savedKind || (state.config !== null && JSON.stringify(state.config) !== JSON.stringify(saved)),
    changeKind: (next: Look) => setState((s) => ({ ...s, kind: next })),
    change: (part: Partial<ViewConfig>) =>
      setState((s) => ({ ...s, config: { ...(s.config ?? saved), ...part } })),
    forget: () => setState((s) => ({ ...s, config: null, kind: null })),
  };
}

export type Viewing = ReturnType<typeof useView>;

/** The columns on screen, in their order. */
export const shownFields = (fields: readonly Field[], config: ViewConfig) =>
  fields.filter((f) => !config.hidden.includes(f.key));

/** One order at a time from a header: first up, then down, then none. */
export function turnSort(config: ViewConfig, key: string): ViewConfig["sort"] {
  const now = config.sort[0]?.field === key ? config.sort[0] : null;
  if (!now) return [{ field: key, descending: false }];
  return now.descending ? [] : [{ field: key, descending: true }];
}
