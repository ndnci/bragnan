"use client";

import { useComputedColorScheme } from "@mantine/core";
import {
  Background,
  Controls,
  Handle,
  MiniMap,
  Position,
  ReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import { groupStatus, layoutRun, type ActivityGraph } from "@/lib/activityGraph";
import { statusColor } from "./status";
import { useToolTitle } from "@/lib/tools";

const NODE_WIDTH = 220;
const NODE_HEIGHT = 56;
const COLUMN = 260;
const ROW = 92;
/** As many steps are seen at once, without a small map of them. */
const ALL_SEEN = 8;

type StepData = {
  title: string;
  detail: string;
  status: string;
  statusLabel: string;
  count: number;
  selected: boolean;
};
type StepNode = Node<StepData, "step">;

function StepBox({ data }: NodeProps<StepNode>) {
  return (
    <div
      className="flex flex-col justify-center gap-1 rounded-xl border bg-surface px-3 text-start shadow-sm"
      style={{
        width: NODE_WIDTH,
        height: NODE_HEIGHT,
        borderColor: data.selected ? "var(--accent)" : "var(--line)",
        boxShadow: data.selected ? "0 0 0 2px var(--accent)" : undefined,
      }}
    >
      <Handle type="target" position={Position.Top} className="!opacity-0" isConnectable={false} />
      <span className="flex items-center gap-2">
        <span
          aria-hidden="true"
          className="h-2 w-2 shrink-0 rounded-full"
          style={{ background: statusColor(data.status) }}
        />
        <span className="min-w-0 flex-1 truncate text-xs font-semibold text-ink">{data.title}</span>
        {data.count > 1 && <span className="shrink-0 text-[11px] text-muted">×{data.count}</span>}
      </span>
      <span className="truncate text-[11px] text-muted">
        {data.detail} · {data.statusLabel}
      </span>
      <Handle type="source" position={Position.Bottom} className="!opacity-0" isConnectable={false} />
    </div>
  );
}

const nodeTypes = { step: StepBox };

/**
 * Known without measuring: every render makes new nodes, and the canvas can lose the measure of the
 * ones before it. A node without one stays hidden, and so do its edges.
 */
const SIZE = {
  initialWidth: NODE_WIDTH,
  initialHeight: NODE_HEIGHT,
  handles: [
    { type: "target" as const, position: Position.Top, x: NODE_WIDTH / 2, y: 0 },
    { type: "source" as const, position: Position.Bottom, x: NODE_WIDTH / 2, y: NODE_HEIGHT },
  ],
};

/** The run's steps as a map: the run down the first column, each helper in its own column. */
export function RunMap({
  graph,
  selected,
  onSelect,
}: {
  graph: ActivityGraph;
  selected: string | null;
  onSelect: (stepIds: string[]) => void;
}) {
  const t = useTranslations("activity");
  const tr = useTranslations("run");
  const title = useToolTitle();
  const scheme = useComputedColorScheme("dark");
  const map = useMemo(() => layoutRun(graph), [graph]);

  const nodes: StepNode[] = map.nodes.map((n) => {
    const first = n.steps[0];
    const status = groupStatus(n.steps);
    return {
      id: n.id,
      type: "step",
      ...SIZE,
      position: { x: n.column * COLUMN, y: n.row * ROW },
      data: {
        title: title(first?.tool, first?.title ?? "") || t(`kind.${first?.kind ?? "tool"}`),
        detail: first?.tool ?? t(`kind.${first?.kind ?? "tool"}`),
        status,
        statusLabel: tr(`stepStatus.${status}`),
        count: n.steps.length,
        selected: n.steps.some((s) => s.id === selected),
      },
      draggable: false,
      connectable: false,
      ariaLabel: `${title(first?.tool, first?.title ?? "")}, ${tr(`stepStatus.${status}`)}`,
    };
  });
  const edges: Edge[] = map.edges.map((e) => ({
    id: e.id,
    source: e.source,
    target: e.target,
    type: "smoothstep",
    animated: e.delegation,
    style: e.delegation ? { strokeDasharray: "4 4" } : undefined,
  }));

  return (
    <div
      className="h-[420px] overflow-hidden rounded-2xl border border-line bg-bg"
      role="group"
      // Its positions are computed from the left.
      dir="ltr"
      aria-label={t("canvasLabel")}
    >
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        forceColorMode={scheme}
        fitView
        fitViewOptions={{ padding: 0.2, maxZoom: 1 }}
        minZoom={0.2}
        nodesConnectable={false}
        nodesDraggable={false}
        elementsSelectable
        onNodeClick={(_, node) => {
          const found = map.nodes.find((n) => n.id === node.id);
          if (found) onSelect(found.steps.map((s) => s.id));
        }}
        ariaLabelConfig={{
          "controls.ariaLabel": t("controls.label"),
          "controls.zoomIn.ariaLabel": t("controls.zoomIn"),
          "controls.zoomOut.ariaLabel": t("controls.zoomOut"),
          "controls.fitView.ariaLabel": t("controls.fit"),
          "minimap.ariaLabel": t("controls.minimap"),
          "node.a11yDescription.default": t("controls.nodeHelp"),
        }}
      >
        <Background gap={20} size={1} />
        <Controls showInteractive={false} />
        {/* It is for finding one's way among many steps: with a few of them, or on a phone, it only hides them. */}
        {map.nodes.length > ALL_SEEN && (
          <MiniMap
            pannable
            zoomable
            className="max-sm:hidden!"
            nodeColor={(n) => statusColor((n.data as StepData).status)}
          />
        )}
      </ReactFlow>
    </div>
  );
}
