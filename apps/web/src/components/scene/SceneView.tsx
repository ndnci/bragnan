"use client";

import "./scene.css";
import { ActionIcon, Skeleton, Slider, Tooltip, useComputedColorScheme } from "@mantine/core";
import { useIntersection } from "@mantine/hooks";
import {
  boundsOf,
  clock,
  duration,
  facesOf,
  FIRST_LOOK,
  modelKind,
  moved,
  readScene,
  saidOf,
  SCENE_FILE,
  type Look,
  type Scene,
} from "@bragnan/client/scene";
import {
  IconMinus,
  IconPlayerPauseFilled,
  IconPlayerPlayFilled,
  IconPlus,
  IconRotate,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { fileContentUrl } from "@/lib/api";
import { useWebGL } from "@/lib/webgl";
import type { Model } from "./SceneCanvas";

const SceneCanvas = dynamic(() => import("./SceneCanvas"), { ssr: false });

type Read = { scene: Scene } | { model: Model } | "reading" | "broken" | "tooLarge" | "gone";

/** A model or a scene of Files, read once it is close to the screen. */
function useSceneFile(id: string | undefined, version: number | undefined, wanted: boolean): Read {
  const [read, setRead] = useState<Read>("reading");
  useEffect(() => {
    if (!id || !wanted) return;
    const ctl = new AbortController();
    const load = async (): Promise<Read> => {
      const response = await fetch(fileContentUrl(id, { version }), {
        credentials: "include",
        signal: ctl.signal,
      });
      if (!response.ok) return "gone";
      if (Number(response.headers.get("content-length") ?? 0) > SCENE_FILE.bytes) {
        ctl.abort();
        return "tooLarge";
      }
      const bytes = await response.arrayBuffer();
      const kind = modelKind(new Uint8Array(bytes, 0, Math.min(64, bytes.byteLength)));
      if (kind !== "scene") return { model: { kind, bytes } };
      const scene = readScene(new TextDecoder().decode(bytes));
      return scene ? { scene } : "broken";
    };
    load().then(setRead, () => !ctl.signal.aborted && setRead("gone"));
    return () => ctl.abort();
  }, [id, version, wanted]);
  return read;
}

/** The same scene as lines of SVG, where the browser has no graphics card to ask. */
function Faces({ scene, look, seconds, dark }: { scene: Scene; look: Look; seconds: number; dark: boolean }) {
  const t = useTranslations("views.scene");
  const bounds = useMemo(() => boundsOf(scene), [scene]);
  const faces = facesOf(scene, seconds, look, bounds, [720, 450], dark);
  if (!faces) return <Said>{t("noWebGL")}</Said>;
  return (
    <svg viewBox="0 0 720 450" className="scene-svg" aria-hidden="true">
      {faces.map((f, i) => (
        <polygon key={i} points={f.points} fill={f.fill} stroke={f.fill} strokeWidth={0.6} />
      ))}
    </svg>
  );
}

const Said = ({ children }: { children: ReactNode }) => (
  <p className="m-0 self-center p-6 text-center text-sm text-muted" role="note">
    {children}
  </p>
);

/**
 * A scene people turn around with the pointer, a finger or the arrow keys, and play back when it
 * moves (ADR-0112). It never starts by itself.
 */
export function SceneView({
  scene: given,
  file,
  version,
  label,
}: {
  scene?: Scene;
  file?: string;
  version?: number;
  label?: string;
}) {
  const t = useTranslations("views.scene");
  const webgl = useWebGL();
  const dark = useComputedColorScheme("light") === "dark";
  const { ref, entry } = useIntersection({ rootMargin: "240px" });
  const near = entry?.isIntersecting ?? false;
  const [met, setMet] = useState(false);
  if (near && !met) setMet(true);

  const read = useSceneFile(given ? undefined : file, version, met);
  const scene = given ?? (typeof read === "object" && "scene" in read ? read.scene : undefined);
  const model = typeof read === "object" && "model" in read ? read.model : undefined;
  const [broken, setBroken] = useState(false);
  const onBroken = useCallback(() => setBroken(true), []);

  const [look, setLook] = useState<Look>(FIRST_LOOK);
  const timeRef = useRef(0);
  const [moment, setMoment] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [modelLasts, setModelLasts] = useState(0);
  const lasts = scene ? duration(scene) : modelLasts;
  const onTime = useCallback(
    (seconds: number) => {
      setMoment(seconds);
      if (seconds >= lasts) setPlaying(false);
    },
    [lasts],
  );
  const pick = (seconds: number) => {
    timeRef.current = seconds;
    setMoment(seconds);
  };
  const play = () => {
    if (!playing && timeRef.current >= lasts) pick(0);
    setPlaying(!playing);
  };

  // Without a graphics card, the clock is ours.
  const drawnByHand = webgl === false && scene !== undefined;
  useEffect(() => {
    if (!drawnByHand || !playing) return;
    let last = performance.now();
    const timer = setInterval(() => {
      const now = performance.now();
      timeRef.current = Math.min(lasts, timeRef.current + (now - last) / 1000);
      last = now;
      onTime(timeRef.current);
    }, 50);
    return () => clearInterval(timer);
  }, [drawnByHand, playing, lasts, onTime]);

  const held = useRef<{ x: number; y: number } | null>(null);
  const drag = (e: PointerEvent) => {
    if (!held.current) return;
    const [x, y] = [e.clientX - held.current.x, e.clientY - held.current.y];
    held.current = { x: e.clientX, y: e.clientY };
    setLook((l) => moved(l, -x * 0.009, y * 0.007));
  };
  const release = () => (held.current = null);
  const onKey = (e: KeyboardEvent) => {
    const step: Record<string, () => void> = {
      ArrowLeft: () => setLook((l) => moved(l, -0.15, 0)),
      ArrowRight: () => setLook((l) => moved(l, 0.15, 0)),
      ArrowUp: () => setLook((l) => moved(l, 0, 0.12)),
      ArrowDown: () => setLook((l) => moved(l, 0, -0.12)),
      "+": () => setLook((l) => moved(l, 0, 0, 1.2)),
      "-": () => setLook((l) => moved(l, 0, 0, 1 / 1.2)),
      ...(lasts > 0 ? { " ": play } : {}),
    };
    const act = step[e.key];
    if (!act || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    act();
  };

  const names = scene ? saidOf(scene) : [];
  const wrong = broken ? "broken" : !given && typeof read === "string" && read !== "reading" ? read : null;
  const waiting = !wrong && (webgl === null || (!scene && !model));
  return (
    <div className="scene" ref={ref}>
      <div
        className="scene-stage"
        role="group"
        aria-label={[label ?? t("title"), names.join(", ")].filter(Boolean).join(": ")}
        tabIndex={0}
        onKeyDown={onKey}
        onPointerDown={(e) => {
          held.current = { x: e.clientX, y: e.clientY };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={drag}
        onPointerUp={release}
        onPointerCancel={release}
        data-testid="scene"
      >
        {wrong ? (
          <Said>{t(wrong)}</Said>
        ) : waiting ? (
          <Skeleton className="h-full! w-full" />
        ) : webgl ? (
          near && (
            <SceneCanvas
              scene={scene}
              model={model}
              look={look}
              dark={dark}
              timeRef={timeRef}
              moment={moment}
              playing={playing}
              onTime={onTime}
              onReady={setModelLasts}
              onBroken={onBroken}
            />
          )
        ) : scene ? (
          <Faces scene={scene} look={look} seconds={moment} dark={dark} />
        ) : (
          <Said>{t("noWebGL")}</Said>
        )}
      </div>
      {!wrong && (
        <div className="scene-bar">
          {lasts > 0 && (
            <>
              <Tooltip label={t(playing ? "pause" : "play")}>
                <ActionIcon
                  variant="light"
                  radius="xl"
                  onClick={play}
                  aria-label={t(playing ? "pause" : "play")}
                >
                  {playing ? (
                    <IconPlayerPauseFilled size={15} aria-hidden="true" />
                  ) : (
                    <IconPlayerPlayFilled size={15} aria-hidden="true" />
                  )}
                </ActionIcon>
              </Tooltip>
              <Slider
                className="min-w-0 flex-1"
                value={moment}
                onChange={(seconds) => {
                  setPlaying(false);
                  pick(seconds);
                }}
                min={0}
                max={lasts}
                step={lasts / 500}
                label={(s) => `${s.toFixed(1)} s`}
                thumbLabel={t("moment")}
                size="sm"
              />
              <span className="shrink-0 text-xs text-muted tabular-nums">
                {clock(moment)} / {clock(lasts)}
              </span>
            </>
          )}
          <span className="ms-auto flex items-center gap-1">
            {(
              [
                ["nearer", IconPlus, () => setLook((l) => moved(l, 0, 0, 1.25))],
                ["farther", IconMinus, () => setLook((l) => moved(l, 0, 0, 0.8))],
                ["firstView", IconRotate, () => setLook(FIRST_LOOK)],
              ] as const
            ).map(([key, Icon, act]) => (
              <Tooltip key={key} label={t(key)}>
                <ActionIcon variant="subtle" color="gray" onClick={act} aria-label={t(key)}>
                  <Icon size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            ))}
          </span>
        </div>
      )}
    </div>
  );
}
