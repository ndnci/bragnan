/**
 * The universe behind the sphere: what Bragnan knows (topics, people, documents…) as small
 * planets. Everything about a planet (its place, its colour, its texture) comes from its id alone,
 * so it is always at the same place, on every visit and every device, whatever is added around it.
 */

export interface UniverseNode {
  id: string;
  kind: string;
  label: string;
  weight: number;
}

export interface UniverseEdge {
  from: string;
  to: string;
  kind: string;
  weight: number;
}

export interface Planet {
  id: string;
  label: string;
  kind: string;
  /** Horizontal and vertical place, as a share of the half width and half height of the view. */
  u: number;
  v: number;
  /** 0 (near) to 1 (far). */
  depth: number;
  /** Radius in scene units. */
  size: number;
  /** Hue (degrees), and how far its second colour is from it. */
  hue: number;
  accent: number;
  /** Which surface it has (see the shader). */
  texture: number;
  /** 0..1, varies the surface and the slow movement. */
  seed: number;
}

export interface Thread {
  /** A planet's id, or `null` for the sphere. */
  from: string | null;
  to: string;
  /** 0..1: how visible it is compared with the others. */
  strength: number;
}

export const TEXTURES = 5;
/** Threads between planets, at most (each planet also has its own to the sphere). */
export const MAX_LINKS = 400;

/** Hues by kind, around the violet of the sphere; each planet moves a little away from its own. */
const HUES: Record<string, number> = {
  context: 256,
  person: 166,
  project: 222,
  topic: 312,
  organization: 280,
  place: 28,
  event: 44,
  document: 204,
  thing: 240,
};

/** Four independent numbers in 0..1 from an id (a small public-domain hash, for placing things, not for security). */
export function randoms(id: string): [number, number, number, number] {
  let [h1, h2, h3, h4] = [1779033703, 3144134277, 1013904242, 2773480762];
  for (let i = 0; i < id.length; i++) {
    const k = id.charCodeAt(i);
    h1 = h2 ^ Math.imul(h1 ^ k, 597399067);
    h2 = h3 ^ Math.imul(h2 ^ k, 2869860233);
    h3 = h4 ^ Math.imul(h3 ^ k, 951274213);
    h4 = h1 ^ Math.imul(h4 ^ k, 2716044179);
  }
  h1 = Math.imul(h3 ^ (h1 >>> 18), 597399067);
  h2 = Math.imul(h4 ^ (h2 >>> 22), 2869860233);
  h3 = Math.imul(h1 ^ (h3 >>> 17), 951274213);
  h4 = Math.imul(h2 ^ (h4 >>> 19), 2716044179);
  h1 ^= h2 ^ h3 ^ h4;
  return [h1, h2 ^ h1, h3 ^ h1, h4 ^ h1].map((h) => (h >>> 0) / 4294967296) as [
    number,
    number,
    number,
    number,
  ];
}

/** A planet from its id, kind and weight only: never from its neighbours or its rank. */
export function planet(node: UniverseNode): Planet {
  const [a, b, c, d] = randoms(node.id);
  const [e, f, g, h] = randoms(`${node.id}*`);
  // Around the sphere, never behind it, up to the edges of the view; the lower part is shared with
  // the composer, so it is flatter.
  const angle = a * Math.PI * 2;
  const radius = 0.47 + 0.55 * Math.sqrt(b);
  const v = Math.sin(angle) * radius;
  // Topics are nearer than what they contain.
  const depth = node.kind === "context" ? 0.1 + 0.55 * c : 0.2 + 0.8 * c;
  const weight = Math.min(1, Math.log2(1 + Math.max(0, node.weight)) / 6);
  const size = (node.kind === "context" ? 0.066 : 0.044) * (0.8 + 0.5 * d) * (1 + 1.1 * weight);
  return {
    id: node.id,
    label: node.label,
    kind: node.kind,
    u: Math.cos(angle) * radius,
    v: v < 0 ? v * 0.72 : v,
    depth,
    size,
    hue: ((HUES[node.kind] ?? 240) + (e - 0.5) * 44 + 360) % 360,
    accent: (f - 0.5) * 80,
    texture: Math.floor(g * TEXTURES),
    seed: h,
  };
}

/** Planets from far to near (the order they are drawn in), and the threads between them. */
export function universe(nodes: UniverseNode[], edges: UniverseEdge[]) {
  // Their place never depends on the others; with hundreds of them they are all drawn a little smaller.
  const crowd = Math.max(0.6, Math.min(1, Math.sqrt(90 / Math.max(1, nodes.length))));
  const planets = nodes
    .map(planet)
    .map((p) => ({ ...p, size: p.size * crowd }))
    .sort((a, b) => b.depth - a.depth || (a.id < b.id ? -1 : 1));
  const known = new Map(nodes.map((n) => [n.id, n]));
  const threads: Thread[] = planets.map((p) => ({
    from: null,
    to: p.id,
    strength: p.kind === "context" ? 1 : 0.5,
  }));
  const seen = new Set<string>();
  const links = edges
    .filter((e) => e.from !== e.to && known.has(e.from) && known.has(e.to))
    .sort((a, b) => b.weight - a.weight || (a.from + a.to < b.from + b.to ? -1 : 1));
  for (const e of links) {
    const key = e.from < e.to ? `${e.from}|${e.to}` : `${e.to}|${e.from}`;
    if (seen.has(key)) continue;
    if (seen.size >= MAX_LINKS) break;
    seen.add(key);
    threads.push({ from: e.from, to: e.to, strength: 0.6 });
  }
  return { planets, threads };
}

/** How large planets are drawn, by the shape of the screen: smaller on a phone held upright. */
export function fit(aspect: number): number {
  return Math.min(1, Math.max(0.5, 0.34 + 0.5 * aspect));
}

/** What happens in the universe while Bragnan works. */
export type UniverseSignal =
  /** A message left for the sphere. */
  | { type: "sent" }
  /** Something already known is being used: its planets light up. */
  | { type: "recalled"; ids: string[] }
  /** Something new may have been learnt: ask for the graph again, newcomers leave the sphere. */
  | { type: "learnt" };

const listeners = new Set<(s: UniverseSignal) => void>();

export function signalUniverse(signal: UniverseSignal) {
  for (const l of listeners) l(signal);
}

export function onUniverseSignal(listener: (s: UniverseSignal) => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
