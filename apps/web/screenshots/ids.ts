import { createHash } from "node:crypto";

// The same commit must give the same pictures. The place, size and surface of every planet around
// the sphere come from the id of what it stands for (src/lib/universe.ts), and a fresh database
// gives new ids: without this, every screen differs on every capture. What the universe shows gets
// an id made from its kind and its name instead, in the pictures and in the static demo's
// recording. The data and the product stay as they are.

/** What the universe shows: a node of GET /memory/graph. */
interface Named {
  id: string;
  kind: string;
  label: string;
}

const UUID = /[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}/g;

/** An id that only depends on `name`, in the shape of the ids the server makes. */
function idOf(name: string): string {
  const h = createHash("sha256").update(name).digest("hex");
  return [h.slice(0, 8), h.slice(8, 12), `8${h.slice(13, 16)}`, `8${h.slice(17, 20)}`, h.slice(20, 32)].join(
    "-",
  );
}

export interface FixedIds {
  /** Puts the fixed ids in place of the server's, in any text. */
  shown: (text: string) => string;
  /** The way back: what the page asks for, with the ids the server knows. */
  real: (text: string) => string;
}

/**
 * A fixed id for each node, from its kind and its label. Two nodes of the same kind and label
 * are told apart by the order they were created in, which is the order of their ids (UUID v7).
 */
export function fixedIds(nodes: Named[]): FixedIds {
  const shown = new Map<string, string>();
  const real = new Map<string, string>();
  for (const { id, kind, label } of [...nodes].sort((a, b) => (a.id < b.id ? -1 : 1))) {
    let fixed = idOf(`${kind}/${label}`);
    for (let i = 2; real.has(fixed); i++) fixed = idOf(`${kind}/${label}/${i}`);
    shown.set(id, fixed);
    real.set(fixed, id);
  }
  const swap = (map: Map<string, string>) => (text: string) => text.replace(UUID, (id) => map.get(id) ?? id);
  return { shown: swap(shown), real: swap(real) };
}
