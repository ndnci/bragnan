"use client";

// The scene of the home screen (@bragnan/presence/stage) on a canvas of the page: the sphere is
// drawn where its button is (its place and size are read from the DOM), so the menu, the badge and
// the keyboard stay plain HTML.
//
// Loaded lazily (next/dynamic, no SSR). Performance guards: one draw call per kind of object, DPR
// capped at 1.5, 30 frames per second at rest and 60 while something moves, nothing drawn when the
// tab is hidden or a panel covers the screen, one still picture under reduced motion.

import type { OrbSpin } from "@bragnan/presence/orbSpin";
import type { Tint } from "@bragnan/presence/tint";
import type { Projection } from "@bragnan/presence/projection";
import { DISTANCE, FOV, REST_FPS, Stage, type Picture, type Projector } from "@bragnan/presence/stage";
import type { PresenceState, Private, SphereTheme } from "@bragnan/presence/states";
import { onUniverseSignal, type Planet, type Thread } from "@bragnan/presence/universe";
import { Canvas, useFrame, useThree } from "@react-three/fiber";
import { useEffect, useState, type RefObject } from "react";
import * as THREE from "three";
import { paperOf } from "../hologram/paper";

export interface UniverseProps {
  state: PresenceState;
  theme: SphereTheme;
  /** The colour the person chose, `null` for the violet. */
  tint: Tint | null;
  reducedMotion: boolean;
  /** The request on screen is private: the sphere closes around the icon that says how. */
  mark: Private | null;
  /** Nothing is drawn while something covers the screen. */
  paused: boolean;
  /** The sphere's button. */
  orb: RefObject<HTMLElement | null>;
  spin: RefObject<OrbSpin>;
  /** What the sphere projects above it. */
  projection: Projection;
  planets: Planet[];
  threads: Thread[];
  /** The graph was loaded: what appears from now on is new. */
  ready: boolean;
  /** Where the planets are on screen, for their names (updated as they move). */
  projectRef: RefObject<Projector | null>;
  /** The device took the graphics back, and did not give them again. */
  onLost: () => void;
}

/** A phone gives the graphics back at once when the app is shown again, or never does. */
const BACK_MS = 1_500;

/**
 * A phone takes the graphics of an app that is left, and an iPhone may keep them: the canvas then stays empty, with no error.
 * Only once the page is seen again: nothing can be drawn before.
 */
function WhenLost({ onLost }: { onLost: () => void }) {
  const gl = useThree((s) => s.gl);
  const invalidate = useThree((s) => s.invalidate);
  useEffect(() => {
    let timer: number | undefined;
    const look = () => {
      window.clearTimeout(timer);
      if (document.visibilityState !== "visible" || !gl.getContext().isContextLost()) return;
      timer = window.setTimeout(() => gl.getContext().isContextLost() && onLost(), BACK_MS);
    };
    const back = () => invalidate();
    const canvas = gl.domElement;
    canvas.addEventListener("webglcontextlost", look);
    canvas.addEventListener("webglcontextrestored", back);
    document.addEventListener("visibilitychange", look);
    return () => {
      window.clearTimeout(timer);
      canvas.removeEventListener("webglcontextlost", look);
      canvas.removeEventListener("webglcontextrestored", back);
      document.removeEventListener("visibilitychange", look);
    };
  }, [gl, invalidate, onLost]);
  return null;
}

function pictureOf(projection: Projection): Picture | null {
  const canvas = paperOf(projection);
  if (!canvas) return null;
  const texture = new THREE.CanvasTexture(canvas);
  texture.premultiplyAlpha = true;
  // Its smaller copies are the light that spills around what is drawn.
  texture.generateMipmaps = true;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  return { texture, refresh: () => (texture.needsUpdate = true) };
}

function Scene({ stage, ...props }: UniverseProps & { stage: Stage }) {
  const { state, theme, tint, reducedMotion, mark, orb, planets, threads, ready, projectRef } = props;
  const gl = useThree((s) => s.gl);

  useEffect(
    () => stage.show({ state, theme, tint, mark, still: reducedMotion }),
    [stage, state, theme, tint, mark, reducedMotion],
  );
  useEffect(() => stage.know(planets, threads, ready), [stage, planets, threads, ready]);
  useEffect(() => {
    projectRef.current = (x, y) => stage.at(x, y, gl.domElement.getBoundingClientRect());
    return () => {
      projectRef.current = null;
    };
  }, [stage, gl, projectRef]);

  useFrame((_, delta) =>
    stage.frame(delta, {
      view: gl.domElement.getBoundingClientRect(),
      orb: orb.current?.getBoundingClientRect(),
      composer: composerHeight(),
      pixelRatio: gl.getPixelRatio(),
    }),
  );

  return <primitive object={stage.root} />;
}

function composerHeight() {
  return Number.parseFloat(document.documentElement.style.getPropertyValue("--composer-height")) || 0;
}

/** Drives `invalidate()`: at rest at a low rate, at full rate while something moves. */
function FrameDriver({
  active,
  stage,
  spin,
  orb,
  changes,
}: {
  active: boolean;
  stage: Stage;
  spin: RefObject<OrbSpin>;
  orb: UniverseProps["orb"];
  changes: unknown[];
}) {
  const invalidate = useThree((s) => s.invalidate);
  useEffect(() => {
    let raf = 0;
    let last = 0;
    let turned = spin.current.orientation;
    let place = "";
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      // Standing still, the sphere still follows the hand, and its place when the page changes
      // around it (a taller composer, a smaller window).
      const box = active ? null : orb.current?.getBoundingClientRect();
      const at = box ? `${box.x} ${box.y} ${box.width}` : "";
      if (!active && spin.current.orientation === turned && at === place) return;
      // A sphere on the move (growing back when the menu opens) is followed at every frame: at the
      // resting rate it would trail behind its button.
      const moving = !active && place !== "" && at !== place;
      const wait = stage.busy || moving ? 0 : 1000 / REST_FPS - 4;
      if (now - last < wait) return;
      place = at;
      turned = spin.current.orientation;
      last = now;
      invalidate();
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [active, invalidate, stage, spin, orb]);
  // Standing still: a few frames after each change, so that colours and places settle.
  useEffect(() => {
    if (active) return;
    let n = 0;
    const id = setInterval(() => {
      invalidate();
      if (++n > 4) clearInterval(id);
    }, 60);
    return () => clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, invalidate, ...changes]);
  return null;
}

export default function UniverseCanvas(props: UniverseProps) {
  const [visible, setVisible] = useState(true);
  const { reducedMotion, projection, spin } = props;
  // Made once, with what never changes for the page.
  const [stage] = useState(() => new Stage(spin.current, projection, pictureOf(projection)));
  const { motion } = stage;
  useEffect(() => () => stage.dispose(), [stage]);

  useEffect(() => {
    const onVisibility = () => setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  useEffect(() => onUniverseSignal((s) => stage.signal(s)), [stage]);

  useEffect(() => {
    if (reducedMotion) return;
    const onMove = (e: PointerEvent) => {
      if (e.pointerType === "mouse")
        motion.pointer.set((e.clientX / window.innerWidth) * 2 - 1, (e.clientY / window.innerHeight) * 2 - 1);
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => window.removeEventListener("pointermove", onMove);
  }, [motion, reducedMotion]);

  return (
    <Canvas
      frameloop="demand"
      flat
      linear
      dpr={[1, 1.5]}
      camera={{ position: [0, 0, DISTANCE], fov: FOV, near: 0.1, far: 40 }}
      gl={{ antialias: true, alpha: true, powerPreference: "low-power" }}
      resize={{ scroll: false }}
      data-testid="universe"
      data-planets={props.planets.length}
    >
      <Scene {...props} stage={stage} />
      <WhenLost onLost={props.onLost} />
      <FrameDriver
        active={visible && !props.paused && !reducedMotion}
        stage={stage}
        spin={props.spin}
        orb={props.orb}
        changes={[props.state, props.theme, props.tint, props.planets, reducedMotion]}
      />
    </Canvas>
  );
}
