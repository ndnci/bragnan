import type { DiagramView, NodeKind } from "./views";

/** A diagram put on a page: where each box is and the way of each arrow, for any client to draw. */
export interface DiagramLayout {
  width: number;
  height: number;
  boxes: {
    id: string;
    kind: NodeKind;
    lines: string[];
    x: number;
    y: number;
    width: number;
    height: number;
  }[];
  arrows: { from: string; to: string; path: string; label?: string; x: number; y: number }[];
}

const LINE = 18;
const CHAR = 7.4;
const MAX_CHARS = 24;
const GAP = 28;

/** Words on lines short enough for a box; a word longer than a line is cut. */
function wrap(label: string): string[] {
  const lines: string[] = [];
  for (const word of label.split(/\s+/).filter(Boolean)) {
    const last = lines[lines.length - 1];
    if (last !== undefined && last.length + 1 + word.length <= MAX_CHARS)
      lines[lines.length - 1] = `${last} ${word}`;
    else for (let i = 0; i < word.length; i += MAX_CHARS) lines.push(word.slice(i, i + MAX_CHARS));
  }
  if (lines.length > 5) return [...lines.slice(0, 4), `${lines[4]!.slice(0, MAX_CHARS - 1)}…`];
  return lines.length > 0 ? lines : [label];
}

export function layoutDiagram({ nodes, links, direction = "down" }: DiagramView): DiagramLayout {
  const down = direction === "down";
  const ids = new Map(nodes.map((n, i) => [n.id, i]));
  const boxes = [...ids.values()].map((i) => {
    const { id, label, kind = "step" } = nodes[i]!;
    const lines = wrap(label);
    const longest = Math.max(...lines.map((l) => l.length));
    // A choice is a diamond: its words need room in the middle.
    const [w, h] = [Math.max(72, longest * CHAR + 28), lines.length * LINE + 22];
    const [width, height] = kind === "choice" ? [w * 1.45, h * 1.7] : [w, h];
    return { id, kind, lines, width, height, x: 0, y: 0, rank: 0 };
  });
  const at = new Map(boxes.map((b, i) => [b.id, i]));
  const edges = links
    .filter((l) => at.has(l.from) && at.has(l.to) && l.from !== l.to)
    .map((l) => ({ ...l, a: at.get(l.from)!, b: at.get(l.to)! }));

  // Each box is after those that lead to it. Going back (a loop) does not count.
  const next = boxes.map((): number[] => []);
  for (const e of edges) next[e.a]!.push(e.b);
  const state = new Uint8Array(boxes.length);
  const order: number[] = [];
  const back = new Set<string>();
  const visit = (i: number) => {
    state[i] = 1;
    for (const j of next[i]!)
      if (state[j] === 1) back.add(`${i} ${j}`);
      else if (state[j] === 0) visit(j);
    state[i] = 2;
    order.push(i);
  };
  boxes.forEach((_, i) => state[i] === 0 && visit(i));
  for (const i of order.reverse())
    for (const j of next[i]!)
      if (!back.has(`${i} ${j}`)) boxes[j]!.rank = Math.max(boxes[j]!.rank, boxes[i]!.rank + 1);

  // Boxes of one rank are put near the middle of what they are linked to, a few times over.
  const ranks: number[][] = [];
  boxes.forEach((b, i) => (ranks[b.rank] ??= []).push(i));
  const place = new Map<number, number>();
  const settle = (rank: number[]) => rank.forEach((i, n) => place.set(i, n - (rank.length - 1) / 2));
  ranks.forEach(settle);
  for (let sweep = 0; sweep < 6; sweep++)
    for (const rank of sweep % 2 === 0 ? ranks : [...ranks].reverse()) {
      const middle = new Map(
        rank.map((i) => {
          const near = edges
            .filter((e) => e.a === i || e.b === i)
            .map((e) => place.get(e.a === i ? e.b : e.a)!);
          return [i, near.length ? near.reduce((a, b) => a + b, 0) / near.length : place.get(i)!];
        }),
      );
      rank.sort((i, j) => middle.get(i)! - middle.get(j)!);
      settle(rank);
    }

  const across = (b: (typeof boxes)[number]) => (down ? b.width : b.height);
  const along = (b: (typeof boxes)[number]) => (down ? b.height : b.width);
  const spans = ranks.map((rank) => rank.reduce((sum, i) => sum + across(boxes[i]!) + GAP, -GAP));
  const widest = Math.max(...spans);
  const labelled = edges.some((e) => e.label);
  let offset = 0;
  ranks.forEach((rank, r) => {
    const depth = Math.max(...rank.map((i) => along(boxes[i]!)));
    let start = (widest - spans[r]!) / 2;
    for (const i of rank) {
      const b = boxes[i]!;
      const [u, v] = [start, offset + (depth - along(b)) / 2];
      [b.x, b.y] = down ? [u, v] : [v, u];
      start += across(b) + GAP;
    }
    offset += depth + (labelled ? 58 : 40) + (down ? 0 : 26);
  });
  const length = offset - (labelled ? 58 : 40) - (down ? 0 : 26);

  // A way back leaves by the side of its rank where no other box stands; it is drawn around them.
  const before = (i: number) => {
    const rank = ranks[boxes[i]!.rank]!;
    return rank.length > 1 && rank[0] === i;
  };
  const ways = edges.filter((e) => boxes[e.a]!.rank >= boxes[e.b]!.rank);
  const [early, late] = [ways.some((e) => before(e.a)) ? 34 : 0, ways.some((e) => !before(e.a)) ? 34 : 0];
  for (const b of boxes) b[down ? "x" : "y"] += early;

  const arrows = edges.map((e) => {
    const [from, to] = [boxes[e.a]!, boxes[e.b]!];
    const loop = from.rank >= to.rank;
    const middle = (b: typeof from) => [b.x + b.width / 2, b.y + b.height / 2] as const;
    const [fx, fy] = middle(from);
    const [tx, ty] = middle(to);
    const r = (n: number) => Math.round(n * 10) / 10;
    let points: number[][];
    if (loop) {
      // Around the side, so that it is not mistaken for the way forward.
      const first = before(e.a);
      const edge = (box: typeof from) => (down ? box.x : box.y) + (first ? 0 : down ? box.width : box.height);
      const side = first ? Math.min(edge(from), edge(to)) - 34 : Math.max(edge(from), edge(to)) + 34;
      points = down
        ? [
            [edge(from), fy],
            [side, fy],
            [side, ty],
            [edge(to), ty],
          ]
        : [
            [fx, edge(from)],
            [fx, side],
            [tx, side],
            [tx, edge(to)],
          ];
    } else if (down) {
      const bend = (from.y + from.height + to.y) / 2;
      points = [
        [fx, from.y + from.height],
        [fx, bend],
        [tx, bend],
        [tx, to.y],
      ];
    } else {
      const bend = (from.x + from.width + to.x) / 2;
      points = [
        [from.x + from.width, fy],
        [bend, fy],
        [bend, ty],
        [to.x, ty],
      ];
    }
    const [p, q, s, t] = points.map((c) => c.map(r).join(" "));
    // Its label is near where it arrives: arrows that leave one box are apart there.
    const near = (axis: 0 | 1) => points[1]![axis]! * 0.35 + points[2]![axis]! * 0.65;
    return {
      from: e.from,
      to: e.to,
      path: `M${p}C${q} ${s} ${t}`,
      label: e.label,
      x: r(near(0)),
      y: r(near(1)),
    };
  });

  const [width, height] = down ? [widest + early + late, length] : [length, widest + early + late];
  return {
    width: Math.ceil(width),
    height: Math.ceil(height),
    boxes: boxes.map(({ rank: _, ...b }) => b),
    arrows,
  };
}
