"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button, Chip, SegmentedControl, Skeleton } from "@mantine/core";
import { IconArrowBackUp } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { useGraph } from "@/lib/api";
import dynamic from "next/dynamic";
import { Card, Empty } from "../ui";

// Sigma.js touches WebGL and window: loaded in the browser only, when the graph is shown.
const SigmaGraph = dynamic(() => import("./SigmaGraph"), { ssr: false });

type Node = Schemas["Node"];
type Edge = Schemas["Edge"];

const KINDS = [
  "person",
  "project",
  "topic",
  "organization",
  "place",
  "event",
  "document",
  "context",
  "thing",
] as const;

/** Same palette as the design reference. */
const COLORS: Record<string, string> = {
  person: "#77c8b3",
  project: "#8eacfa",
  topic: "#d7a1cd",
  organization: "#a99cf4",
  place: "#e1ae78",
  event: "#e1ae78",
  document: "#9bb4c9",
  context: "#c9b37a",
  thing: "#b7b7c8",
};

const W = 640;
const H = 380;

interface Point {
  id: string;
  x: number;
  y: number;
  fx: number;
  fy: number;
}

/** Deterministic force layout (same graph → same picture). */
export function layout(nodes: Node[], edges: Edge[], center: string | null) {
  const n = nodes.length;
  const pts: Point[] = nodes.map((node, i) => {
    const a = (i / Math.max(n, 1)) * Math.PI * 2;
    const r = 80 + (i % 5) * 22;
    return { id: node.id, x: W / 2 + Math.cos(a) * r, y: H / 2 + Math.sin(a) * r, fx: 0, fy: 0 };
  });
  const byId = new Map(pts.map((p) => [p.id, p]));
  const links: [Point, Point][] = [];
  for (const e of edges) {
    const a = byId.get(e.from);
    const b = byId.get(e.to);
    if (a && b) links.push([a, b]);
  }
  const pinned = center ? byId.get(center) : undefined;
  const push = (a: Point, b: Point, dx: number, dy: number) => {
    a.fx += dx;
    a.fy += dy;
    b.fx -= dx;
    b.fy -= dy;
  };
  for (let step = 0; step < 220; step++) {
    const cool = 1 - step / 220;
    for (const p of pts) {
      p.fx = (W / 2 - p.x) * 0.01;
      p.fy = (H / 2 - p.y) * 0.01;
    }
    pts.forEach((a, i) => {
      for (const b of pts.slice(i + 1)) {
        const dx = a.x - b.x;
        const dy = a.y - b.y;
        const d2 = Math.max(dx * dx + dy * dy, 25);
        const d = Math.sqrt(d2);
        const f = 1800 / d2;
        push(a, b, (dx / d) * f, (dy / d) * f);
      }
    });
    for (const [a, b] of links) {
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const d = Math.max(Math.sqrt(dx * dx + dy * dy), 1);
      const f = (d - 70) * 0.04;
      push(a, b, (dx / d) * f, (dy / d) * f);
    }
    const max = 12 * cool + 0.5;
    for (const p of pts) {
      p.x = Math.max(24, Math.min(W - 24, p.x + Math.max(-max, Math.min(max, p.fx))));
      p.y = Math.max(20, Math.min(H - 28, p.y + Math.max(-max, Math.min(max, p.fy))));
    }
    if (pinned) {
      pinned.x = W / 2;
      pinned.y = H / 2;
    }
  }
  return { byId, links };
}

/** WebGL2 is needed by Sigma.js; without it the SVG drawing is used. */
function hasWebGL2() {
  try {
    return typeof document !== "undefined" && Boolean(document.createElement("canvas").getContext("webgl2"));
  } catch {
    return false;
  }
}

const RELATIONS = new Set(["mentioned_with", "in_context", "mentions"]);

/** The knowledge graph: people, projects, topics, documents and how they connect (M-005, W-008). */
export function GraphView() {
  const t = useTranslations("memory");
  const [center, setCenter] = useState<string | null>(null);
  const [depth, setDepth] = useState("1");
  const [kinds, setKinds] = useState<string[]>([]);
  const graph = useGraph(center, kinds, center ? Number(depth) : 2);
  const [selected, setSelected] = useState<string | null>(null);
  const [webgl] = useState(hasWebGL2);
  const data = graph.data;
  const drawn = useMemo(() => (data ? layout(data.nodes, data.edges, center) : null), [data, center]);
  const hidden = data ? Object.values(data.hidden as Record<string, number>).reduce((a, b) => a + b, 0) : 0;
  const byId = useMemo(() => new Map((data?.nodes ?? []).map((n) => [n.id, n])), [data]);
  const node = selected ? byId.get(selected) : undefined;

  const explore = (id: string) => {
    setSelected(id);
    setCenter(id);
  };
  const relation = (kind: string) =>
    RELATIONS.has(kind) ? t(`graph.relations.${kind}`) : kind.replaceAll("_", " ");
  const connections = node
    ? (data?.edges ?? [])
        .filter((e) => e.from === node.id || e.to === node.id)
        .map((e) => ({ edge: e, other: byId.get(e.from === node.id ? e.to : e.from) }))
        .filter((c): c is { edge: Edge; other: Node } => Boolean(c.other))
        .sort((a, b) => b.edge.weight - a.edge.weight)
    : [];
  const list = [...(data?.nodes ?? [])].sort((a, b) => b.weight - a.weight).slice(0, 40);

  return (
    <Card
      id="graph-title"
      title={t("graph.title")}
      intro={t("graph.intro")}
      actions={
        center && (
          <>
            <SegmentedControl
              size="xs"
              value={depth}
              onChange={setDepth}
              aria-label={t("graph.depth")}
              data={["1", "2", "3"].map((d) => ({ value: d, label: t("graph.steps", { count: Number(d) }) }))}
            />
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconArrowBackUp size={14} />}
              onClick={() => {
                setCenter(null);
                setSelected(null);
              }}
            >
              {t("graph.whole")}
            </Button>
          </>
        )
      }
    >
      <Chip.Group multiple value={kinds} onChange={setKinds}>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t("graph.filter")}>
          {KINDS.map((k) => (
            <Chip key={k} value={k} size="xs" variant="light" color="accent">
              <span className="inline-flex items-center gap-1">
                <span
                  className="inline-block h-2 w-2 rounded-full"
                  style={{ background: COLORS[k] }}
                  aria-hidden="true"
                />
                {t(`kinds.${k}`)}
              </span>
            </Chip>
          ))}
        </div>
      </Chip.Group>
      {!data || !drawn ? (
        <Skeleton height={360} radius="lg" />
      ) : data.nodes.length === 0 ? (
        <Empty>{t("graph.empty")}</Empty>
      ) : (
        <div className="grid gap-3 md:grid-cols-[minmax(0,1fr)_240px]">
          <div className="overflow-hidden rounded-xl border border-line bg-surface">
            {webgl ? (
              <SigmaGraph
                nodes={data.nodes}
                edges={data.edges}
                positions={drawn.byId}
                colors={COLORS}
                selected={selected}
                onSelect={explore}
              />
            ) : (
              <SvgGraph
                nodes={data.nodes}
                drawn={drawn}
                selected={selected}
                center={center}
                onSelect={explore}
              />
            )}
          </div>
          <aside
            className="flex max-h-[380px] min-w-0 flex-col gap-2 overflow-auto"
            aria-label={t("graph.side")}
          >
            {node ? (
              <>
                <div>
                  <b className="block truncate text-sm">{node.label}</b>
                  <span className="text-xs text-muted">
                    {t(`kinds.${node.kind}`)} · {t("graph.weight", { count: node.weight })}
                  </span>
                </div>
                <span className="text-xs font-medium text-muted">{t("graph.connections")}</span>
                {connections.length === 0 ? (
                  <Empty>{t("graph.noConnections")}</Empty>
                ) : (
                  <ul className="m-0 flex list-none flex-col gap-1 p-0">
                    {connections.map(({ edge, other }) => (
                      <li key={`${edge.from}-${edge.to}-${edge.kind}`}>
                        <NodeButton
                          node={other}
                          note={relation(edge.kind)}
                          onClick={() => explore(other.id)}
                        />
                      </li>
                    ))}
                  </ul>
                )}
              </>
            ) : (
              <>
                <span className="text-xs font-medium text-muted">
                  {t("graph.inView", { count: data.nodes.length })}
                </span>
                <ul className="m-0 flex list-none flex-col gap-1 p-0">
                  {list.map((n) => (
                    <li key={n.id}>
                      <NodeButton node={n} note={t(`kinds.${n.kind}`)} onClick={() => explore(n.id)} />
                    </li>
                  ))}
                </ul>
              </>
            )}
          </aside>
        </div>
      )}
      <p className="m-0 text-xs text-muted" aria-live="polite">
        {node ? t("graph.selected", { name: node.label, kind: t(`kinds.${node.kind}`) }) : t("graph.hint")}
        {hidden > 0 && ` ${t("graph.hidden", { count: hidden })}`}
      </p>
    </Card>
  );
}

function NodeButton({ node, note, onClick }: { node: Node; note: string; onClick: () => void }) {
  const t = useTranslations("memory");
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={t("graph.explore", { name: node.label })}
      className="flex w-full min-w-0 items-center gap-2 rounded-lg px-2 py-1 text-start text-sm hover:bg-surface focus-visible:bg-surface"
    >
      <span
        className="inline-block h-2 w-2 shrink-0 rounded-full"
        style={{ background: COLORS[node.kind] ?? COLORS.thing }}
        aria-hidden="true"
      />
      <span className="min-w-0 flex-1 truncate">{node.label}</span>
      <span className="shrink-0 text-xs text-muted">{note}</span>
    </button>
  );
}

/** Drawing without WebGL: the same layout as SVG. Exploring goes through the list beside it. */
function SvgGraph({
  nodes,
  drawn,
  selected,
  center,
  onSelect,
}: {
  nodes: Node[];
  drawn: ReturnType<typeof layout>;
  selected: string | null;
  center: string | null;
  onSelect: (id: string) => void;
}) {
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="block h-auto w-full" aria-hidden="true">
      {drawn.links.map(([a, b]) => (
        <line
          key={`${a.id}-${b.id}`}
          x1={a.x}
          y1={a.y}
          x2={b.x}
          y2={b.y}
          stroke="var(--color-muted, #888)"
          strokeOpacity={0.35}
        />
      ))}
      {nodes.map((node) => {
        const p = drawn.byId.get(node.id);
        if (!p) return null;
        const r = Math.min(4 + Math.sqrt(node.weight) * 2, 14);
        const color = COLORS[node.kind] ?? COLORS.thing;
        const active = selected === node.id || center === node.id;
        return (
          <g key={node.id} className="cursor-pointer" onClick={() => onSelect(node.id)}>
            <circle cx={p.x} cy={p.y} r={r * 1.9} fill={color} opacity={active ? 0.3 : 0.12} />
            <circle cx={p.x} cy={p.y} r={r} fill={color} />
            <text x={p.x} y={p.y + r + 12} textAnchor="middle" fontSize={11} fill="currentColor">
              {node.label.length > 22 ? `${node.label.slice(0, 21)}…` : node.label}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
