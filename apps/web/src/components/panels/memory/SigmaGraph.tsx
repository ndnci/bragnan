"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Tooltip } from "@mantine/core";
import { IconFocusCentered, IconZoomIn, IconZoomOut } from "@tabler/icons-react";
import Graph from "graphology";
import { useTranslations } from "next-intl";
import { useEffect, useRef } from "react";
import Sigma, { DEFAULT_STYLES } from "sigma";

type Node = Schemas["Node"];
type Edge = Schemas["Edge"];

export interface SigmaGraphProps {
  nodes: Node[];
  edges: Edge[];
  /** Starting positions (the deterministic layout), so the same graph always looks the same. */
  positions: Map<string, { x: number; y: number }>;
  colors: Record<string, string>;
  selected: string | null;
  onSelect: (id: string) => void;
}

function cssVar(name: string, fallback: string) {
  if (typeof window === "undefined") return fallback;
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

/** WebGL rendering of the memory graph (Sigma.js): zoom, pan, hover labels, click to explore. */
export default function SigmaGraph({ nodes, edges, positions, colors, selected, onSelect }: SigmaGraphProps) {
  const t = useTranslations("memory.graph");
  const box = useRef<HTMLDivElement>(null);
  const sigma = useRef<Sigma | null>(null);
  const graph = useRef<Graph | null>(null);
  const select = useRef(onSelect);
  useEffect(() => {
    select.current = onSelect;
  }, [onSelect]);

  useEffect(() => {
    if (!box.current) return;
    const g = new Graph({ multi: false, type: "undirected" });
    for (const n of nodes) {
      const p = positions.get(n.id) ?? { x: 0, y: 0 };
      g.addNode(n.id, {
        x: p.x,
        // Screen y grows downwards, graph y upwards.
        y: -p.y,
        size: Math.min(4 + Math.sqrt(n.weight) * 2, 14),
        color: colors[n.kind] ?? colors.thing,
        label: n.label,
        kind: n.kind,
      });
    }
    const line = cssVar("--muted", "#888");
    for (const e of edges) {
      if (!g.hasNode(e.from) || !g.hasNode(e.to) || g.hasEdge(e.from, e.to)) continue;
      g.addEdge(e.from, e.to, { size: Math.min(1 + Math.log2(1 + e.weight), 4), color: line });
    }
    const s = new Sigma(g, box.current, {
      // Sizes are pixels, so one lone node does not fill the whole view.
      settings: {
        labelDensity: 0.6,
        labelRenderedSizeThreshold: 6,
        zoomDuration: 200,
        itemSizesReference: "screen",
        stagePadding: 40,
      },
      // Replacing the node styles drops the defaults: keep them and set the label's colour, and
      // that of the plate behind it under the pointer, which is white unless told otherwise.
      styles: {
        ...DEFAULT_STYLES,
        nodes: {
          ...DEFAULT_STYLES.nodes,
          labelColor: cssVar("--ink", "#222"),
          backdropColor: cssVar("--surface-2", "#fff"),
          backdropShadowColor: "rgba(0, 0, 0, 0.18)",
          backdropCornerRadius: 8,
        },
      },
    });
    s.on("clickNode", ({ node }) => select.current(node));
    sigma.current = s;
    graph.current = g;
    return () => {
      s.kill();
      sigma.current = null;
      graph.current = null;
    };
  }, [nodes, edges, positions, colors]);

  // The selected node and its neighbours stay bright; the rest fades.
  useEffect(() => {
    const g = graph.current;
    if (!g) return;
    const keep = new Set<string>();
    if (selected && g.hasNode(selected)) {
      keep.add(selected);
      g.forEachNeighbor(selected, (n) => keep.add(n));
    }
    g.forEachNode((id, a) => {
      const base = colors[a.kind as string] ?? colors.thing;
      g.setNodeAttribute(id, "color", keep.size === 0 || keep.has(id) ? base : `${base}55`);
    });
  }, [selected, colors, nodes]);

  const camera = () => sigma.current?.getCamera();
  return (
    <div className="relative">
      <div ref={box} className="h-[380px] w-full" aria-hidden="true" data-testid="memory-graph-canvas" />
      <div className="absolute right-2 top-2 flex flex-col gap-1">
        <Tooltip label={t("zoomIn")}>
          <ActionIcon
            variant="default"
            size="sm"
            aria-label={t("zoomIn")}
            onClick={() => void camera()?.zoomIn()}
          >
            <IconZoomIn size={14} />
          </ActionIcon>
        </Tooltip>
        <Tooltip label={t("zoomOut")}>
          <ActionIcon
            variant="default"
            size="sm"
            aria-label={t("zoomOut")}
            onClick={() => void camera()?.zoomOut()}
          >
            <IconZoomOut size={14} />
          </ActionIcon>
        </Tooltip>
        <Tooltip label={t("fit")}>
          <ActionIcon
            variant="default"
            size="sm"
            aria-label={t("fit")}
            onClick={() => void camera()?.reset()}
          >
            <IconFocusCentered size={14} />
          </ActionIcon>
        </Tooltip>
      </div>
    </div>
  );
}
