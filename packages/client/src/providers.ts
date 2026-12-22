import type { Schemas } from "@bragnan/sdk";

type Named = { label: string; kind: string };
type Catalog = { kind: string; label: string }[] | undefined;

/** The provider made of the models that run on this server (ADR-0087). */
export const BUILT_IN = "local_models";

/** "Ollama (local)" → "Ollama". */
const bare = (label: string) => label.replace(/\s*\([^()]*\)\s*$/, "").trim();

/** The real provider behind a name ("OpenRouter"), or null when the name already says it. */
export function providerKind(p: Named, catalog: Catalog): string | null {
  const full = catalog?.find((c) => c.kind === p.kind)?.label ?? p.kind;
  const said = [full, bare(full)].some((k) => k.toLowerCase() === p.label.trim().toLowerCase());
  return said ? null : bare(full);
}

/**
 * How a model provider is named wherever people choose or read one: "Personal (OpenRouter)", or
 * just "OpenRouter". Components use `useProviderName`.
 */
export function providerName(p: Named, catalog: Catalog, thisServer = p.label): string {
  // What is installed on this server has no service behind it: its name is in the person's language.
  if (p.kind === BUILT_IN) return thisServer;
  const kind = providerKind(p, catalog);
  if (kind) return `${p.label} (${kind})`;
  return catalog?.find((c) => c.kind === p.kind)?.label ?? p.label;
}

/** Whether a provider can hear or speak, as its kind says; the one of this server, as its models say. */
export function hasVoice(
  p: Pick<Schemas["ProviderDto"], "kind" | "enabled" | "built_in"> & {
    models: Pick<Schemas["ModelDto"], "uses">[];
  },
  catalog: { kind: string; capabilities: { transcription: boolean; speech: boolean } }[] | undefined,
): boolean {
  const can = catalog?.find((c) => c.kind === p.kind)?.capabilities;
  if (!p.enabled || !(can?.transcription || can?.speech)) return false;
  return !p.built_in || p.models.some((m) => m.uses?.some((u) => u === "transcription" || u === "speech"));
}
