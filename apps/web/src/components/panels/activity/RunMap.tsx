"use client";

import { useComputedColorScheme } from "@mantine/core";
import {
  Background,
  Controls,
  Handle,
  MarkerType,
  MiniMap,
  Position,
  ReactFlow,
  type Edge,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useTranslations } from "next-intl";
import { useEffect, useMemo, useRef } from "react";
import { groupStatus, isLive, layoutRun, type ActivityGraph } from "@/lib/activityGraph";
import { openingView, slide } from "@/lib/mapView";
import { usePhone } from "@/lib/screen";
import { useToolTitle } from "@/lib/tools";
import { stepLook } from "../../run/stepIcons";
import { statusColor } from "./status";

const WIDTH = 224;
const HEIGHT = 76;
/** Between two steps, along the thread, and between the request and each of its helpers. */
const ALONG = 52;
const ASIDE = 34;
/** As many steps are seen at once, without a small map of them. */
const ALL_SEEN = 5;

type StepData = {
  title: string;
  /** The name of the tool, as Permissions and the timeline write it. */
  tool: string | null;
  /** The words of what was asked, in place of a state. */
  words: string | null;
  look: ReturnType<typeof stepLook>;
  status: string;
  statusLabel: string;
  count: number;
  selected: boolean;
  /** The thread goes from left to right. */
  across: boolean;
};
type StepNode = Node<StepData, "step">;

function StepBox({ data }: NodeProps<StepNode>) {
  const { icon: Sign, color } = data.look;
  return (
    <div
      className="flex items-center gap-2.5 rounded-2xl border bg-surface px-2.5 text-start shadow-sm transition-colors hover:border-[var(--accent)]"
      style={{
        width: WIDTH,
        height: HEIGHT,
        borderColor: data.selected ? "var(--accent)" : "var(--line)",
        boxShadow: data.selected ? "0 0 0 2px var(--accent)" : undefined,
      }}
    >
      <Handle
        type="target"
        position={data.across ? Position.Left : Position.Top}
        className="!opacity-0"
        isConnectable={false}
      />
      <span
        aria-hidden="true"
        className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl"
        style={{
          background: `var(--mantine-color-${color}-light)`,
          color: `var(--mantine-color-${color}-light-color)`,
        }}
      >
        <Sign size={22} stroke={1.7} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-baseline gap-1.5">
          <span className="min-w-0 flex-1 truncate text-[12.5px] font-semibold text-ink" dir="auto">
            {data.title}
          </span>
          {data.count > 1 && (
            <span className="shrink-0 rounded-full bg-[var(--mantine-color-gray-light)] px-1.5 text-[10.5px] font-semibold text-muted">
              ×{data.count}
            </span>
          )}
        </span>
        {data.tool && <span className="truncate font-mono text-[10.5px] text-muted">{data.tool}</span>}
        {data.words ? (
          <span className="line-clamp-2 text-[11px] leading-tight text-muted" dir="auto">
            {data.words}
          </span>
        ) : (
          <span className="flex items-center gap-1.5 text-[11px] text-muted">
            <span
              aria-hidden="true"
              className={`h-2 w-2 shrink-0 rounded-full ${data.status === "running" ? "motion-safe:animate-pulse" : ""}`}
              style={{ background: statusColor(data.status) }}
            />
            <span className="truncate">{data.statusLabel}</span>
          </span>
        )}
      </span>
      <Handle
        type="source"
        position={data.across ? Position.Right : Position.Bottom}
        className="!opacity-0"
        isConnectable={false}
      />
    </div>
  );
}

const nodeTypes = { step: StepBox };

/**
 * Known without measuring: every render makes new nodes, and the canvas can lose the measure of the
 * ones before it. A node without one stays hidden, and so do its edges.
 */
const size = (across: boolean) => ({
  initialWidth: WIDTH,
  initialHeight: HEIGHT,
  handles: across
    ? [
        { type: "target" as const, position: Position.Left, x: 0, y: HEIGHT / 2 },
        { type: "source" as const, position: Position.Right, x: WIDTH, y: HEIGHT / 2 },
      ]
    : [
        { type: "target" as const, position: Position.Top, x: WIDTH / 2, y: 0 },
        { type: "source" as const, position: Position.Bottom, x: WIDTH / 2, y: HEIGHT },
      ],
});

/**
 * The steps of a request as a map, from left to right, or from top to bottom on a phone: the request on the
 * first line, each helper on a line of its own. It opens on steps one can read, not on all of them.
 */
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
  const across = !usePhone();
  const map = useMemo(() => layoutRun(graph), [graph]);
  const box = useRef<HTMLDivElement>(null);
  const flow = useRef<ReactFlowInstance<StepNode> | null>(null);

  const nodes: StepNode[] = map.nodes.map((n) => {
    const first = n.steps[0];
    const status = groupStatus(n.steps);
    const along = n.row * ((across ? WIDTH : HEIGHT) + ALONG);
    const aside = n.column * ((across ? HEIGHT : WIDTH) + ASIDE);
    const asked = n.kind === "request";
    // A model step is recorded under the name of its model, which says nothing of what it did.
    const thought = n.kind === "respond" || n.kind === "model";
    const name = asked
      ? tr("request")
      : (!thought && title(first?.tool, first?.title ?? "")) || t(`kind.${n.kind}`);
    return {
      id: n.id,
      type: "step",
      ...size(across),
      position: across ? { x: along, y: aside } : { x: aside, y: along },
      data: {
        title: name,
        tool: first?.tool ?? null,
        words: asked ? graph.run.title || null : null,
        look: stepLook({ kind: n.kind, tool: first?.tool }),
        status,
        statusLabel: tr(`stepStatus.${status}`),
        count: n.steps.length,
        selected: n.steps.some((s) => s.id === selected),
        across,
      },
      draggable: false,
      connectable: false,
      ariaLabel: `${name}, ${tr(`stepStatus.${status}`)}`,
    };
  });
  const running = new Set(nodes.filter((n) => n.data.status === "running").map((n) => n.id));
  const edges: Edge[] = map.edges.map((e) => ({
    id: e.id,
    source: e.source,
    target: e.target,
    type: "smoothstep",
    pathOptions: { borderRadius: 14 },
    animated: running.has(e.target),
    markerEnd: { type: MarkerType.ArrowClosed, width: 16, height: 16, color: "var(--muted)" },
    style: { stroke: "var(--muted)", ...(e.delegation ? { strokeDasharray: "4 4" } : {}) },
  }));

  // The wheel follows the thread, and gives the window back its own at both ends.
  const width = Math.max(0, ...nodes.map((n) => n.position.x)) + WIDTH;
  useEffect(() => {
    const el = box.current;
    if (!el || !across) return;
    const turn = (e: WheelEvent) => {
      const at = flow.current?.getViewport();
      if (!at || e.ctrlKey || e.metaKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      const x = slide(at, e.deltaMode === 1 ? e.deltaY * 20 : e.deltaY, width, el.clientWidth);
      if (x === at.x) return;
      e.preventDefault();
      e.stopPropagation();
      void flow.current?.setViewport({ ...at, x });
    };
    el.addEventListener("wheel", turn, { passive: false, capture: true });
    return () => el.removeEventListener("wheel", turn, { capture: true });
  }, [across, width]);

  /** A request at work opens on the step it is at; one that is over, on its first ones. */
  const open = (instance: ReactFlowInstance<StepNode>) => {
    flow.current = instance;
    const el = box.current;
    if (!el) return;
    const own = map.nodes.filter((n) => n.runId === graph.run.id).at(-1)?.id;
    const at = isLive(graph.run.status)
      ? (nodes.find((n) => running.has(n.id)) ?? nodes.find((n) => n.id === own))
      : nodes[0];
    void instance.setViewport(
      openingView(
        nodes.map((n) => ({ ...n.position, width: WIDTH, height: HEIGHT })),
        at ? { ...at.position, width: WIDTH, height: HEIGHT } : undefined,
        { width: el.clientWidth, height: el.clientHeight },
      ),
    );
  };

  return (
    <div
      ref={box}
      className="h-[clamp(260px,calc(100dvh_-_430px),460px)] overflow-hidden rounded-2xl border border-line bg-bg max-sm:h-[62dvh]"
      role="group"
      // Its positions are computed from the left.
      dir="ltr"
      aria-label={t("canvasLabel")}
    >
      <ReactFlow<StepNode>
        // Turned to its other side, it is another map.
        key={across ? "across" : "down"}
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        forceColorMode={scheme}
        onInit={open}
        fitViewOptions={{ padding: 0.1, maxZoom: 1 }}
        minZoom={0.15}
        zoomOnScroll={false}
        preventScrolling={false}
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
