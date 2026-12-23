/**
 * What is behind the home screen: the sphere, the universe of what Bragnan knows and the hologram. It
 * is the scene of the web app (@bragnan/presence/stage), drawn here in a view of its own that never
 * changes size: an open keyboard only covers it. Decorative for a screen reader: the sphere's button
 * says what it is doing, and Memory lists the same things.
 */
import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { PixelRatio, StyleSheet, useColorScheme, useWindowDimensions, View } from "react-native";
import { GLView, type ExpoWebGLRenderingContext } from "expo-gl";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { PerspectiveCamera, Scene, WebGLRenderer } from "three";
import { GlInk } from "@bragnan/presence/glInk";
import type { OrbSpin } from "@bragnan/presence/orbSpin";
import { Projection, type Box } from "@bragnan/presence/projection";
import { DISTANCE, FOV, REST_FPS, Stage } from "@bragnan/presence/stage";
import type { PresenceState, Private } from "@bragnan/presence/states";
import { onUniverseSignal, universe } from "@bragnan/presence/universe";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Morning } from "./Morning";
import type { Places } from "./place";
import { StillOrb } from "./StillOrb";
import { useStill } from "./still";

/** Finer than this nobody sees a difference, and the phone warms up (pixels per point). */
const FINEST = 2;
/** How fast the sphere goes to its new place (the `k` of `e^(-k t)`). */
const PACE = 7;
/** How finely the ball is cut. */
const DETAIL = 32;
/** Pictures drawn after a change where nothing moves by itself. */
const SETTLE = 8;

interface What {
  state: PresenceState;
  mark: Private | null;
  places: Places;
  composer: number;
  /** Something else is in front, or the app is not. */
  paused: boolean;
}

export function Sky({
  spin,
  projection,
  ink,
  ...what
}: What & { spin: RefObject<OrbSpin>; projection: Projection; ink: GlInk }) {
  const { state, mark, places } = what;
  const theme = useColorScheme() === "dark" ? "dark" : "light";
  const still = useStill();
  const { width, height } = useWindowDimensions();
  // Kept at its largest: on Android the window shrinks with the keyboard.
  const [size, setSize] = useState({ width, height });
  if (width !== size.width || height > size.height) setSize({ width, height });
  const [failed, setFailed] = useState(false);
  const { planets, threads, ready } = useKnown();
  const paintInk = useRef<(() => void) | null>(null);
  const [stage] = useState(
    () =>
      new Stage(
        spin.current,
        projection,
        { texture: ink.texture, refresh: () => paintInk.current?.() },
        DETAIL,
      ),
  );
  const latest = useRef({ ...what, still });
  /** Pictures still to draw where nothing moves by itself. */
  const left = useRef(SETTLE);
  const stop = useRef<(() => void) | null>(null);

  useEffect(() => {
    latest.current = { ...what, still };
    left.current = SETTLE;
  });
  useEffect(() => stage.show({ state, theme, mark, still }), [stage, state, theme, mark, still]);
  useEffect(() => {
    stage.know(planets, threads, ready);
    left.current = SETTLE;
  }, [stage, planets, threads, ready]);
  useEffect(() => onUniverseSignal((s) => stage.signal(s)), [stage]);
  useEffect(
    () => () => {
      stop.current?.();
      stage.dispose();
    },
    [stage],
  );

  const scale = Math.max(1, PixelRatio.get() / FINEST);
  const inner = { width: size.width / scale, height: size.height / scale };

  const start = (gl: ExpoWebGLRenderingContext) => {
    stop.current?.();
    try {
      stop.current = run(gl, { stage, ink, projection, latest, left, spin, paintInk, size });
    } catch (e) {
      if (__DEV__) console.warn(e);
      setFailed(true);
    }
  };

  return (
    <View
      pointerEvents="none"
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      style={[StyleSheet.absoluteFill, styles.sky]}
    >
      {theme === "light" && <Morning />}
      {failed ? (
        <StillOrb state={state} theme={theme} box={places.orb} />
      ) : (
        <GLView
          key={`${size.width} ${size.height}`}
          // Fewer pixels than the screen has, stretched to it.
          style={{ ...inner, transform: [{ scale }], transformOrigin: "top left" }}
          onContextCreate={start}
          msaaSamples={2}
        />
      )}
    </View>
  );
}

/** What Bragnan knows, as planets; asked for again when it may have learnt something. */
function useKnown() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const id = instance?.id;
  const graph = useQuery({
    queryKey: ["universe", id],
    staleTime: 60_000,
    queryFn: () => unwrap(api.GET("/api/v1/memory/graph", { params: { query: { depth: 2, limit: 150 } } })),
  });
  useEffect(
    () =>
      onUniverseSignal((s) => {
        if (s.type === "learnt") void qc.invalidateQueries({ queryKey: ["universe", id] });
      }),
    [qc, id],
  );
  return useMemo(
    () => ({ ...universe(graph.data?.nodes ?? [], graph.data?.edges ?? []), ready: !graph.isPending }),
    [graph.data, graph.isPending],
  );
}

interface Run {
  stage: Stage;
  ink: GlInk;
  projection: Projection;
  latest: RefObject<What & { still: boolean }>;
  left: RefObject<number>;
  spin: RefObject<OrbSpin>;
  paintInk: RefObject<(() => void) | null>;
  size: { width: number; height: number };
}

/** Draws until it is told to stop, which is what it returns. */
function run(gl: ExpoWebGLRenderingContext, r: Run): () => void {
  const { stage, latest, left, spin, size, projection } = r;
  const { drawingBufferWidth: w, drawingBufferHeight: h } = gl;
  // three.js sets options of the page's images that this context does not have, and says nothing of ours.
  const store = gl.pixelStorei.bind(gl);
  gl.pixelStorei = (name, value) => {
    if (name === gl.UNPACK_FLIP_Y_WEBGL) store(name, value);
  };
  const canvas = {
    width: w,
    height: h,
    clientWidth: w,
    clientHeight: h,
    style: {},
    addEventListener() {},
    removeEventListener() {},
    getContext: () => gl,
  };
  const renderer = new WebGLRenderer({
    canvas: canvas as unknown as HTMLCanvasElement,
    context: gl,
    alpha: true,
    antialias: true,
  });
  renderer.setSize(w, h, false);
  renderer.setClearColor(0, 0);
  r.paintInk.current = () => r.ink.render(renderer);
  const scene = new Scene();
  scene.add(stage.root);
  const camera = new PerspectiveCamera(FOV, w / h, 0.1, 40);
  camera.position.z = DISTANCE;
  const view: Box = { left: 0, top: 0, ...size };

  const { orb: at } = latest.current.places;
  const orb = { ...at };
  projection.box = { getBoundingClientRect: () => holo ?? NOWHERE };
  let holo: Box | null = null;
  let last = 0;
  let turned = spin.current.orientation;
  let frame = 0;
  const tick = (now: number) => {
    frame = requestAnimationFrame(tick);
    const { places, paused, still, composer } = latest.current;
    if (paused) return;
    const to = places.orb;
    const far = Math.abs(to.left - orb.left) + Math.abs(to.top - orb.top) + Math.abs(to.width - orb.width);
    const { orientation } = spin.current;
    if (still) {
      // Nothing moves by itself, but the sphere follows the hand.
      if (orientation === turned && left.current <= 0) return;
      left.current--;
    } else if (now - last < (stage.busy || far > 0.5 ? 0 : 1000 / REST_FPS - 4)) return;
    turned = orientation;
    const delta = last === 0 ? 0.016 : (now - last) / 1000;
    last = now;
    const k = still ? 1 : 1 - Math.exp(-Math.min(delta, 0.1) * PACE);
    for (const side of ["left", "top", "width", "height"] as const) orb[side] += (to[side] - orb[side]) * k;
    // Its last place stays while the light goes out.
    holo = places.hologram ?? holo;
    stage.frame(delta, { view, orb, composer, pixelRatio: w / size.width });
    renderer.render(scene, camera);
    gl.endFrameEXP();
  };
  frame = requestAnimationFrame(tick);
  return () => {
    cancelAnimationFrame(frame);
    r.paintInk.current = null;
    projection.box = null;
    scene.remove(stage.root);
    renderer.dispose();
  };
}

const NOWHERE: Box = { left: 0, top: 0, width: 0, height: 0 };

const styles = StyleSheet.create({
  // Always from the left, as it is counted, also where lines are read from right to left.
  sky: { overflow: "hidden", direction: "ltr" },
});
