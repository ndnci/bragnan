"use client";

import { useReducedMotion } from "@mantine/hooks";
import { useQueryClient } from "@tanstack/react-query";
import dynamic from "next/dynamic";
import {
  Component,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { memoryKeys, useUniverse } from "@/lib/api";
import type { OrbSpin } from "@bragnan/presence/orbSpin";
import type { Private } from "@/lib/requestLimits";
import { useUi, type PresenceState } from "@/lib/store";
import { onUniverseSignal, universe, type Planet } from "@bragnan/presence/universe";
import { useTint } from "@/lib/accent";
import { useWebGL, withoutWebGL } from "@/lib/webgl";
import type { Projection } from "@bragnan/presence/projection";
import type { SphereTheme } from "@bragnan/presence/states";
import type { Projector } from "@bragnan/presence/stage";
import { UniverseStill } from "./UniverseStill";

/** How many times the scene is made again when the device takes the graphics back, before it is drawn without them. */
const MOST_AGAIN = 3;

const UniverseCanvas = dynamic(() => import("./UniverseCanvas"), { ssr: false });

/** The scene is a decoration: when it breaks, as when the graphics are lost while it is being made, the page stays. */
class Decoration extends Component<{ onBroken: () => void; children: ReactNode }, { broken: boolean }> {
  override state = { broken: false };
  static getDerivedStateFromError() {
    return { broken: true };
  }
  override componentDidCatch() {
    this.props.onBroken();
  }
  override render() {
    return this.state.broken ? null : this.props.children;
  }
}

/**
 * What is behind the home screen: the sphere, and everything Bragnan knows around it. Decorative
 * for assistive technologies (Memory lists the same things), so the pointer alone gives names.
 */
export function Universe({
  state,
  theme,
  mark,
  orb,
  spin,
  projection,
  calm = false,
}: {
  state: PresenceState;
  theme: SphereTheme;
  /** The request on screen is private, and how. */
  mark: Private | null;
  orb: RefObject<HTMLElement | null>;
  spin: RefObject<OrbSpin>;
  /** What the sphere projects above it. */
  projection: Projection;
  /** Nothing moves but the sphere's own state: as for who asks their system for less motion. */
  calm?: boolean;
}) {
  const webgl = useWebGL();
  const tint = useTint();
  const reducedMotion = (useReducedMotion() ?? false) || calm;
  // Nothing moves behind a panel or the setup assistant: their blur would be redrawn every frame.
  const paused = useUi((s) => s.panel !== null || s.onboardingOpen);
  const graph = useUniverse();
  const { planets, threads } = useMemo(
    () => universe(graph.data?.nodes ?? [], graph.data?.edges ?? []),
    [graph.data],
  );
  const projectRef = useRef<Projector | null>(null);
  const [again, setAgain] = useState(0);
  const onLost = useCallback(() => {
    if (again < MOST_AGAIN) setAgain(again + 1);
    else withoutWebGL();
  }, [again]);

  const qc = useQueryClient();
  useEffect(
    () =>
      onUniverseSignal((s) => {
        if (s.type === "learnt") void qc.invalidateQueries({ queryKey: memoryKeys.universe });
      }),
    [qc],
  );

  return (
    <>
      <div aria-hidden="true" className="universe pointer-events-none fixed inset-0 z-0 overflow-hidden">
        {webgl === true && (
          <Decoration key={again} onBroken={onLost}>
            <UniverseCanvas
              onLost={onLost}
              state={state}
              theme={theme}
              tint={tint}
              mark={mark}
              reducedMotion={reducedMotion}
              paused={paused}
              orb={orb}
              spin={spin}
              projection={projection}
              planets={planets}
              threads={threads}
              ready={!graph.isPending}
              projectRef={projectRef}
            />
          </Decoration>
        )}
        {webgl === false && <UniverseStill planets={planets} threads={threads} theme={theme} tint={tint} />}
        {/* Towards the composer the universe dissolves into the page. */}
        <div className="universe-veil absolute inset-x-0 bottom-0" />
      </div>
      {webgl === true && <PlanetName projectRef={projectRef} />}
    </>
  );
}

/**
 * The name of the planet under the pointer, on the empty parts of the screen. It is beside the universe, not in it: all
 * that is in it goes by behind the page, and the greeting covered the names.
 */
function PlanetName({ projectRef }: { projectRef: RefObject<Projector | null> }) {
  const [hit, setHit] = useState<{ planet: Planet; x: number; y: number; radius: number } | null>(null);
  useEffect(() => {
    let frame = 0;
    const onMove = (e: PointerEvent) => {
      if (e.pointerType !== "mouse") return;
      cancelAnimationFrame(frame);
      const empty = e.target instanceof Element && e.target.closest("[data-sky]") === e.target;
      frame = requestAnimationFrame(() =>
        setHit(empty ? (projectRef.current?.(e.clientX, e.clientY) ?? null) : null),
      );
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", onMove);
    };
  }, [projectRef]);
  if (!hit) return null;
  return (
    <span
      aria-hidden="true"
      data-testid="planet-name"
      className="pointer-events-none fixed z-[5] max-w-[220px] -translate-x-1/2 truncate rounded-lg border border-line bg-surface px-2 py-1 text-[11px] text-ink shadow-sm"
      style={{ left: hit.x, top: hit.y + hit.radius + 8 }}
    >
      {hit.planet.label}
    </span>
  );
}
