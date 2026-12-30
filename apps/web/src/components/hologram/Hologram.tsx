"use client";

import { Tooltip, UnstyledButton, useComputedColorScheme } from "@mantine/core";
import { useReducedMotion } from "@mantine/hooks";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { fileContentUrl, useRunBrowser } from "@/lib/api";
import { useHologram } from "@/lib/preferences";
import type { PanelId } from "@/lib/routes";
import { isTerminal, type RunStep, type RunView } from "@/lib/runStream";
import { openSubject, useUi } from "@/lib/store";
import { subjectOfTool, useToolText, useToolTitle, type TOOL_GROUPS, type ToolGroup } from "@/lib/tools";
import { useWebGL } from "@/lib/webgl";
import { previewKind } from "../panels/files/format";
import { actsOf, Director, type Act } from "@bragnan/presence/director";
import type { Seen } from "@bragnan/presence/draw";
import { HEIGHT, Pen, WIDTH } from "@bragnan/presence/pen";
import { drawScenes, inksOf, type Projection } from "@bragnan/presence/projection";
import { useTint } from "@/lib/accent";
import { SCENE_OF_TOOL, type Scene } from "@bragnan/presence/scenes";

// Every built-in tool has its line, or this does not compile.
SCENE_OF_TOOL satisfies Record<(typeof TOOL_GROUPS)[ToolGroup][number], Scene | null>;

/** The light scatters, then its place closes (milliseconds; `.hologram[data-out]`). */
const LEAVE_MS = 950;
const NOTHING: Seen = { picture: null, ratio: 1.6 };

/** The screen where what a scene shows really is. */
const PLACE: Partial<Record<Scene, PanelId>> = {
  find: "files",
  calendar: "calendar",
  tasks: "tasks",
  table: "tables",
  memory: "memory",
  talks: "requests",
  vault: "vault",
  apps: "apps",
  automation: "automations",
};

/**
 * What the sphere projects above it while it works (ADR-0126): a scene for what it is doing, with its
 * name on hover, that opens the real place. The light itself is drawn by the 3D scene, where this
 * button is; without it, or when nothing should move, a still picture is drawn here.
 */
export function Hologram({
  view,
  runId,
  projection,
  discreet,
  flat,
  onLive,
}: {
  view: RunView;
  runId: string;
  projection: Projection;
  /** In the page, as a picture: no sphere projects it. */
  flat: boolean;
  /** A private request: the pages it reads are not projected. */
  discreet: boolean;
  /** Opens the live view of its browser. */
  onLive: () => void;
}) {
  const [wished] = useHologram();
  const on = useDirected(view, wished);
  const [kept, setKept] = useState<readonly Act<RunStep>[]>(on);
  if (on.length > 0 && kept !== on) setKept(on);
  const out = on.length === 0;
  useEffect(() => {
    if (!out) return;
    const gone = setTimeout(() => setKept([]), LEAVE_MS);
    return () => clearTimeout(gone);
  }, [out]);

  const waits = view.approvals.some((a) => a.status === "pending");
  const seen = useSeen(view, runId, on[0]?.scene, discreet);
  // The same scenes in the same order are the same picture, whatever the actions.
  const scenes = on.map((a) => a.scene).join(" ");
  useEffect(() => {
    projection.show(scenes ? { scenes: scenes.split(" ") as Scene[], seen, waits } : null);
  }, [projection, scenes, seen, waits]);
  useEffect(
    () => () => {
      projection.show(null);
      projection.box = null;
    },
    [projection],
  );

  if (kept.length === 0) return null;
  return (
    <Stage
      acts={kept}
      out={out}
      seen={seen}
      view={view}
      runId={runId}
      projection={projection}
      flat={flat}
      onLive={onLive}
    />
  );
}

function Stage({
  acts,
  out,
  seen,
  view,
  runId,
  projection,
  flat,
  onLive,
}: {
  acts: readonly Act<RunStep>[];
  out: boolean;
  seen: Seen;
  view: RunView;
  runId: string;
  projection: Projection;
  flat: boolean;
  onLive: () => void;
}) {
  const t = useTranslations("hologram");
  const menu = useTranslations("menu.items");
  const title = useToolTitle();
  const about = useToolText("about");
  const webgl = useWebGL();
  const still = useReducedMotion() ?? false;
  const openPanel = useUi((s) => s.openPanel);
  const openHelpers = useUi((s) => s.openHelpers);
  const showDetails = useUi((s) => s.showDetails);
  const { step, scene } = acts[0]!;
  const browser = useRunBrowser(runId, BROWSER.has(scene));

  const action = title(step.tool, step.title);
  const subject = view.steps.find((s) => s.id === step.id)?.subject;
  const place = PLACE[scene];
  let opens: string;
  let open: () => void;
  if (BROWSER.has(scene) && browser.data?.open) [opens, open] = [t("open.browser"), onLive];
  else if (scene === "helpers") [opens, open] = [t("open.helpers"), () => openHelpers(runId)];
  else if (subject) [opens, open] = [t("open.made"), () => openSubject(subject) || showDetails(true, runId)];
  else if (place && place in PLACES)
    [opens, open] = [
      t("open.place", { place: menu(PLACES[place as keyof typeof PLACES]) }),
      () => openPanel(place),
    ];
  else [opens, open] = [t("open.details"), () => showDetails(true, runId)];

  return (
    <Tooltip
      multiline
      maw={300}
      position="right"
      events={{ hover: true, focus: true, touch: false }}
      label={
        <span className="flex flex-col gap-1">
          <b>{action}</b>
          {step.tool && subjectOfTool(step.tool) && <span>{about(step.tool, "")}</span>}
          {acts.length > 1 && <span>{t("more", { count: acts.length - 1 })}</span>}
          <span className="opacity-70">{opens}</span>
        </span>
      }
    >
      <UnstyledButton
        ref={(el: HTMLButtonElement | null) => projection.place(flat ? null : el)}
        className="hologram"
        data-out={out || undefined}
        data-flat={flat || undefined}
        data-scene={scene}
        data-testid="hologram"
        aria-label={`${t("label", { action })}. ${opens}`}
        onClick={() => void open()}
      >
        {(flat || webgl === false || still) && (
          <>
            {!flat && <span className="hologram-beam" aria-hidden="true" />}
            <Still acts={acts} seen={seen} />
          </>
        )}
      </UnstyledButton>
    </Tooltip>
  );
}

const PLACES = {
  files: "files.label",
  calendar: "calendar.label",
  tasks: "tasks.label",
  tables: "tables.label",
  memory: "memory.label",
  requests: "requests.label",
  vault: "vault.label",
  apps: "apps.label",
  automations: "automations.label",
} as const satisfies Partial<Record<PanelId, string>>;

/** The moment of each scene that says the most, where nothing moves. */
function Still({ acts, seen }: { acts: readonly Act<RunStep>[]; seen: Seen }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const theme = useComputedColorScheme("dark") === "light" ? "light" : "dark";
  const tint = useTint();
  useEffect(() => {
    const c = canvas.current?.getContext("2d");
    if (c)
      drawScenes(
        new Pen(c, inksOf(theme, tint)),
        acts.map((a) => a.scene),
        0,
        seen,
        true,
      );
  }, [acts, seen, theme, tint]);
  return (
    <canvas
      ref={canvas}
      width={WIDTH}
      height={HEIGHT}
      aria-hidden="true"
      className="relative h-full w-full"
    />
  );
}

/** What to project now: what it does goes faster than one can look (`Director`). */
function useDirected(view: RunView, wished: boolean): readonly Act<RunStep>[] {
  const [director] = useState(() => new Director<RunStep>());
  const [on, setOn] = useState<readonly Act<RunStep>[]>([]);
  const { steps, phase } = view;
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const over = isTerminal(phase);
    const acts = wished && !over ? actsOf(steps) : [];
    const ask = () => {
      const { on, again } = director.next(acts, over || !wished, performance.now());
      setOn((before) => (alike(before, on) ? before : on));
      if (again !== null) timer = setTimeout(ask, again + 10);
    };
    ask();
    return () => clearTimeout(timer);
  }, [director, steps, phase, wished]);
  return on;
}

const alike = (a: readonly Act<RunStep>[], b: readonly Act<RunStep>[]) =>
  a.length === b.length && a.every((x, i) => x.step.id === b[i]!.step.id && x.scene === b[i]!.scene);

const BROWSER: ReadonlySet<Scene> = new Set(["browser", "act", "download"]);

/** The real picture of a scene, when there is one: the page its browser shows, or what was just made. */
function useSeen(view: RunView, runId: string, scene: Scene | undefined, discreet: boolean): Seen {
  const [seen, setSeen] = useState<Seen & { of: Scene }>();
  const watched = scene !== undefined && BROWSER.has(scene) && !discreet;
  const made =
    scene === "image"
      ? view.created.flatMap((m) => m.files).findLast((f) => previewKind(f.mime, f.name) === "image")?.id
      : undefined;
  useEffect(() => {
    if (!scene || (!watched && !made)) return;
    let left = false;
    const load = (src: string) => {
      const picture = new Image();
      picture.onload = () => {
        if (!left)
          setSeen({ picture, ratio: picture.naturalWidth / picture.naturalHeight || 1.6, of: scene });
      };
      picture.src = src;
    };
    if (made) load(fileContentUrl(made, {}));
    // A glance: a picture every two seconds at most, only while this is on screen.
    let source: EventSource | undefined;
    const watch = () => {
      source?.close();
      source = undefined;
      if (!watched || document.visibilityState !== "visible") return;
      source = new EventSource(`/api/v1/runs/${runId}/browser/frames?glance=true`, { withCredentials: true });
      source.addEventListener("frame", (e) => {
        const f = JSON.parse((e as MessageEvent<string>).data) as { type: string; data: string };
        // Empty from a browser that draws no page: the drawing of the scene stays.
        if (f.data) load(`data:${f.type};base64,${f.data}`);
      });
      source.addEventListener("end", () => source?.close());
    };
    watch();
    document.addEventListener("visibilitychange", watch);
    return () => {
      left = true;
      source?.close();
      document.removeEventListener("visibilitychange", watch);
    };
  }, [scene, watched, made, runId]);
  const current = seen && scene && (seen.of === scene || (watched && BROWSER.has(seen.of)));
  return current ? seen : NOTHING;
}
