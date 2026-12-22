"use client";

// One WebGL scene for the whole home screen: the presence sphere and, behind it, the universe of
// what Bragnan knows. The sphere is drawn where its button is on the page (its place and size are
// read from the DOM), so the menu, the badge and the keyboard stay plain HTML.
//
// Loaded lazily (next/dynamic, no SSR). Performance guards: one draw call per kind of object, DPR
// capped at 1.5, 30 frames per second at rest and 60 while something moves, nothing drawn when the
// tab is hidden or a panel covers the screen, one still picture under reduced motion.

import { Canvas, useFrame, useThree } from "@react-three/fiber";
import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import * as THREE from "three";
import type { OrbSpin } from "@/lib/orbSpin";
import type { PresenceState } from "@/lib/store";
import { fit, onUniverseSignal, randoms, type Planet, type Thread } from "@/lib/universe";
import type { Private } from "@/lib/requestLimits";
import { beamFragment, beamVertex, paneFragment, paneVertex } from "../hologram/light";
import type { Projection } from "../hologram/projection";
import { markGeometry } from "../sphere/mark";
import { fragmentShader, markFragmentShader, markVertexShader, vertexShader } from "../sphere/shaders";
import {
  hex,
  palettes,
  sphereTargets,
  stateColors,
  type SphereTarget,
  type SphereTheme,
} from "../sphere/states";
import * as shaders from "./shaders";

const FOV = 40;
const TAN = Math.tan((FOV * Math.PI) / 360);
/** From the camera to the plane of the sphere: half the view is 1 unit high there. */
const DISTANCE = 1 / TAN;
const REST_FPS = 30;
const SEGMENTS = 22;
const DUST = 420;
const BIRTH_SECONDS = 2.4;
const SIGNAL_SECONDS = 1.1;

export interface UniverseProps {
  state: PresenceState;
  theme: SphereTheme;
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
}

/** The planet at a point of the screen. */
export type Projector = (
  x: number,
  y: number,
) => { planet: Planet; x: number; y: number; radius: number } | null;

type Uniform<T> = { value: T };

function makeUniforms() {
  return {
    // Shared by every object of the scene.
    uTime: { value: 0 },
    uDistance: { value: DISTANCE },
    uTan: { value: TAN },
    uAspect: { value: 1 },
    uFit: { value: 1 },
    uParallax: { value: new THREE.Vector2() },
    uOrb: { value: new THREE.Vector3() },
    uReveal: { value: 0 },
    uStates: { value: null } as Uniform<THREE.DataTexture | null>,
    uState: { value: new THREE.Color() },
    uFlash: { value: 0 },
    uLight: { value: 0 },
    uBackground: { value: new THREE.Color() },
    uThread: { value: new THREE.Color() },
    uThreadAlpha: { value: 0.2 },
    uStrength: { value: 1 },
    uPixelRatio: { value: 1 },
    // The sphere.
    uEnergy: { value: 0.15 },
    uPulse: { value: 0 },
    uDim: { value: 0 },
    uVeil: { value: 0 },
    uStateMix: { value: 0 },
    uBase0: { value: new THREE.Color() },
    uBase1: { value: new THREE.Color() },
    uBase2: { value: new THREE.Color() },
    uBase3: { value: new THREE.Color() },
    uLine: { value: new THREE.Vector4() },
    uMajor: { value: new THREE.Vector4() },
    uHigh: { value: new THREE.Vector4() },
    uRim: { value: new THREE.Vector4() },
    uDotHsl: { value: new THREE.Vector3() },
    // The hologram.
    uPicture: { value: null } as Uniform<THREE.Texture | null>,
    uClock: { value: 0 },
    uForm: { value: 0 },
    uBeam: { value: 0 },
    uPale: { value: 1 },
  };
}
type Uniforms = ReturnType<typeof makeUniforms>;

/** What each planet is going through; kept by id when the graph changes. */
interface Life {
  birth: number;
  /** Seconds before it leaves the sphere. */
  wait: number;
  glow: number;
  /** Place of the signal on its thread, 0 when there is none. */
  signal: number;
}

/** Everything that changes from one frame to the next, outside React. */
class Motion {
  lives = new Map<string, Life>();
  flash = 0;
  /** Seconds since a message left the composer, or null. */
  sent: number | null = null;
  pointer = new THREE.Vector2();
  ready = false;

  get busy(): boolean {
    if (this.flash > 0.02 || this.sent !== null) return true;
    for (const l of this.lives.values()) if (l.birth < 1 || l.signal > 0 || l.glow > 0.02) return true;
    return false;
  }

  /** The planets on screen: newcomers are born once the first picture was shown. */
  settle(planets: Planet[], ready: boolean, still: boolean) {
    const next = new Map<string, Life>();
    let born = 0;
    for (const p of planets) {
      const known = this.lives.get(p.id);
      const fresh = this.ready && !still;
      next.set(p.id, known ?? { birth: fresh ? 0 : 1, wait: fresh ? 0.25 * born++ : 0, glow: 0, signal: 0 });
    }
    this.lives = next;
    if (ready) this.ready = true;
  }

  call(ids: string[], still: boolean) {
    for (const id of ids) {
      const l = this.lives.get(id);
      if (!l) continue;
      if (still) l.glow = 1;
      else if (l.signal === 0) l.signal = 0.001;
    }
  }

  step(dt: number) {
    this.flash *= Math.exp(-dt * 2.1);
    for (const l of this.lives.values()) {
      if (l.birth < 1) {
        if (l.wait > 0) l.wait -= dt;
        else {
          if (l.birth === 0) this.flash = Math.max(this.flash, 0.6);
          l.birth = Math.min(1, l.birth + dt / BIRTH_SECONDS);
          if (l.birth === 1) l.glow = 1;
        }
      }
      if (l.signal > 0) {
        l.signal += dt / SIGNAL_SECONDS;
        if (l.signal >= 1) {
          l.signal = 0;
          l.glow = 1;
        }
      } else if (l.glow > 0) {
        // Stays lit for a few seconds, then goes back to rest.
        l.glow = l.glow < 0.02 ? 0 : l.glow * Math.exp(-dt * 0.28);
      }
    }
  }
}

const quad = new Float32Array([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0]);

function planetGeometry(planets: Planet[]) {
  const g = new THREE.InstancedBufferGeometry();
  g.setAttribute("position", new THREE.BufferAttribute(quad, 3));
  g.setIndex([0, 1, 2, 0, 2, 3]);
  const n = planets.length;
  const place = new Float32Array(n * 3);
  const look = new Float32Array(n * 4);
  const color = new Float32Array(n * 3);
  const accent = new Float32Array(n * 3);
  const c = new THREE.Color();
  planets.forEach((p, i) => {
    place.set([p.u, p.v, p.depth], i * 3);
    look.set([p.size, p.seed, p.texture, i], i * 4);
    c.setHSL(p.hue / 360, 0.52, 0.62, THREE.LinearSRGBColorSpace).toArray(color, i * 3);
    c.setHSL(((((p.hue + p.accent) % 360) + 360) / 360) % 1, 0.6, 0.78, THREE.LinearSRGBColorSpace).toArray(
      accent,
      i * 3,
    );
  });
  g.setAttribute("aPlace", new THREE.InstancedBufferAttribute(place, 3));
  g.setAttribute("aLook", new THREE.InstancedBufferAttribute(look, 4));
  g.setAttribute("aColor", new THREE.InstancedBufferAttribute(color, 3));
  g.setAttribute("aAccent", new THREE.InstancedBufferAttribute(accent, 3));
  g.instanceCount = n;
  return g;
}

function threadGeometry(planets: Planet[], threads: Thread[]) {
  const index = new Map(planets.map((p, i) => [p.id, i]));
  const vertices = threads.length * SEGMENTS * 2;
  const at = {
    position: new Float32Array(vertices * 3),
    aT: new Float32Array(vertices),
    aFrom: new Float32Array(vertices * 3),
    aTo: new Float32Array(vertices * 3),
    aSeeds: new Float32Array(vertices * 4),
    aIndex: new Float32Array(vertices * 2),
  };
  let v = 0;
  for (const t of threads) {
    const to = planets[index.get(t.to)!]!;
    const from = t.from === null ? null : planets[index.get(t.from)!]!;
    // A thread of the sphere bends like the path its planet was born on (same seed).
    const seed = from ? randoms(`${from.id}${to.id}`)[0] : to.seed;
    for (let s = 0; s < SEGMENTS; s++) {
      for (const end of [s, s + 1]) {
        at.aT[v] = end / SEGMENTS;
        at.aFrom.set(from ? [from.u, from.v, from.depth] : [0, 0, 0], v * 3);
        at.aTo.set([to.u, to.v, to.depth], v * 3);
        at.aSeeds.set([from?.seed ?? 0, to.seed, seed, t.strength], v * 4);
        at.aIndex.set([from ? index.get(from.id)! : -1, index.get(to.id)!], v * 2);
        v++;
      }
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.BufferAttribute(at.position, 3));
  g.setAttribute("aT", new THREE.BufferAttribute(at.aT, 1));
  g.setAttribute("aFrom", new THREE.BufferAttribute(at.aFrom, 3));
  g.setAttribute("aTo", new THREE.BufferAttribute(at.aTo, 3));
  g.setAttribute("aSeeds", new THREE.BufferAttribute(at.aSeeds, 4));
  g.setAttribute("aIndex", new THREE.BufferAttribute(at.aIndex, 2));
  return g;
}

function dustGeometry() {
  const data = new Float32Array(DUST * 4);
  for (let i = 0; i < DUST; i++) {
    const [a, b, c, d] = randoms(`dust ${i}`);
    data.set([a * 2.3 - 1.15, b * 2.3 - 1.15, c, d], i * 4);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.BufferAttribute(new Float32Array(DUST * 3), 3));
  g.setAttribute("aDust", new THREE.BufferAttribute(data, 4));
  return g;
}

function Scene(props: UniverseProps & { motion: Motion }) {
  const { state, theme, reducedMotion, mark, orb, spin, projection } = props;
  const { planets, threads, ready, motion, projectRef } = props;
  const { size, gl } = useThree();
  const uniforms = useMemo(() => makeUniforms(), []);
  const materials = useMemo(() => makeMaterials(uniforms), [uniforms]);
  useEffect(() => () => Object.values(materials).forEach((m) => m.dispose()), [materials]);
  const planetsGeometry = useMemo(() => planetGeometry(planets), [planets]);
  const threadsGeometry = useMemo(() => threadGeometry(planets, threads), [planets, threads]);
  const dust = useMemo(() => dustGeometry(), []);
  const turned = useRef<THREE.Group>(null);
  const ball = useRef<THREE.Mesh>(null);
  const halo = useRef<THREE.Mesh>(null);
  const comet = useRef<THREE.Mesh>(null);
  const icon = useRef<THREE.Mesh>(null);
  const beam = useRef<THREE.Mesh>(null);
  const pane = useRef<THREE.Mesh>(null);
  const picture = useMemo(() => pictureOf(projection), [projection]);
  useEffect(() => () => picture?.dispose(), [picture]);
  useEffect(() => projection.ink(theme), [projection, theme]);
  // The last one stays while the sphere opens again.
  const [drawn, setDrawn] = useState(mark);
  if (mark && mark !== drawn) setDrawn(mark);
  const iconGeometry = useMemo(() => (drawn ? markGeometry(drawn) : null), [drawn]);
  useEffect(() => () => iconGeometry?.dispose(), [iconGeometry]);
  useEffect(() => () => planetsGeometry.dispose(), [planetsGeometry]);
  useEffect(() => () => threadsGeometry.dispose(), [threadsGeometry]);
  useEffect(() => () => dust.dispose(), [dust]);

  const states = useMemo(() => {
    const t = new THREE.DataTexture(
      new Float32Array(Math.max(1, planets.length) * 4),
      Math.max(1, planets.length),
      1,
      THREE.RGBAFormat,
      THREE.FloatType,
    );
    motion.settle(planets, ready, reducedMotion);
    return t;
  }, [planets, ready, reducedMotion, motion]);
  useEffect(() => () => states.dispose(), [states]);

  const target = sphereTargets[state];
  const stateColor = useMemo(() => hex(stateColors[theme][target.state]), [theme, target.state]);

  useEffect(() => paint(uniforms, theme), [theme, uniforms]);

  useEffect(() => {
    projectRef.current = (x, y) => {
      const rect = gl.domElement.getBoundingClientRect();
      let best: ReturnType<Projector> = null;
      let nearest = Infinity;
      for (const p of planets) {
        const px = rect.left + ((p.u + 1) / 2) * rect.width;
        const py = rect.top + ((1 - p.v) / 2) * rect.height;
        const radius = (p.size * fit(rect.width / rect.height) * (1 - 0.58 * p.depth) * rect.height) / 2;
        const d = Math.hypot(px - x, py - y) - radius;
        if (d < 12 && d < nearest) {
          nearest = d;
          best = { planet: p, x: px, y: py, radius };
        }
      }
      return best;
    };
    return () => {
      projectRef.current = null;
    };
  }, [planets, gl, projectRef]);

  useFrame((_, delta) => {
    advance(Math.min(delta, 0.1), {
      uniforms,
      states,
      motion,
      planets,
      target,
      stateColor,
      veiled: mark !== null,
      still: reducedMotion,
      aspect: size.width / size.height,
      gl,
      box: orb.current?.getBoundingClientRect(),
      spin: spin.current,
      turned: turned.current,
      ball: ball.current,
      halo: halo.current,
      comet: comet.current,
      icon: icon.current,
    });
    if (!reducedMotion)
      project(Math.min(delta, 0.1), {
        uniforms,
        projection,
        picture,
        aspect: size.width / size.height,
        gl,
        beam: beam.current,
        pane: pane.current,
        pointer: motion.pointer,
      });
  });

  return (
    <>
      <points geometry={dust} material={materials.dust} frustumCulled={false} renderOrder={0} />
      <lineSegments
        geometry={threadsGeometry}
        material={materials.threads}
        frustumCulled={false}
        renderOrder={1}
      />
      <mesh geometry={planetsGeometry} material={materials.planets} frustumCulled={false} renderOrder={2} />
      <mesh geometry={planetsGeometry} material={materials.sparks} frustumCulled={false} renderOrder={3} />
      <mesh ref={halo} material={materials.halo} renderOrder={4}>
        <planeGeometry args={[2, 2]} />
      </mesh>
      <mesh ref={beam} material={materials.beam} visible={false} renderOrder={5}>
        <planeGeometry args={[2, 2]} />
      </mesh>
      <mesh ref={pane} material={materials.pane} visible={false} renderOrder={6}>
        <planeGeometry args={[2, 2, 24, 1]} />
      </mesh>
      <group ref={turned}>
        <mesh ref={ball} material={materials.ball} rotation={[0.35, 0, 0.12]} renderOrder={5}>
          <icosahedronGeometry args={[1, 48]} />
        </mesh>
      </group>
      {iconGeometry && (
        <mesh ref={icon} geometry={iconGeometry} material={materials.icon} visible={false} renderOrder={6} />
      )}
      <mesh ref={comet} material={materials.comet} visible={false} renderOrder={7} scale={[0.05, 0.11, 1]}>
        <planeGeometry args={[2, 2]} />
      </mesh>
    </>
  );
}

/**
 * Every material reads the same uniforms. They are made here and not in JSX, because React Three
 * Fiber copies the uniforms given to `<shaderMaterial>`: numbers would no longer be shared.
 */
function makeMaterials(uniforms: Uniforms) {
  const layer = (vertex: string, fragment: string) =>
    new THREE.ShaderMaterial({
      uniforms,
      vertexShader: vertex,
      fragmentShader: fragment,
      transparent: true,
      depthWrite: false,
    });
  return {
    dust: layer(shaders.dustVertex, shaders.dustFragment),
    threads: layer(shaders.threadVertex, shaders.threadFragment),
    planets: layer(shaders.planetVertex, shaders.planetFragment),
    sparks: layer(shaders.sparkVertex, shaders.glowFragment),
    halo: layer(shaders.haloVertex, shaders.haloFragment),
    comet: layer(shaders.cometVertex, shaders.glowFragment),
    ball: new THREE.ShaderMaterial({ uniforms, vertexShader, fragmentShader }),
    beam: light(uniforms, beamVertex, beamFragment),
    pane: light(uniforms, paneVertex, paneFragment),
    // Inside the ball, which hides nothing of it.
    icon: new THREE.ShaderMaterial({
      uniforms,
      vertexShader: markVertexShader,
      fragmentShader: markFragmentShader,
      transparent: true,
      depthTest: false,
      depthWrite: false,
    }),
  };
}

/** Light laid over the page: its colours are already multiplied by their strength. */
function light(uniforms: Uniforms, vertex: string, fragment: string) {
  return new THREE.ShaderMaterial({
    uniforms,
    vertexShader: vertex,
    fragmentShader: fragment,
    transparent: true,
    premultipliedAlpha: true,
    depthWrite: false,
    side: THREE.DoubleSide,
  });
}

function pictureOf(projection: Projection) {
  if (!projection.canvas) return null;
  const t = new THREE.CanvasTexture(projection.canvas);
  t.premultiplyAlpha = true;
  // Its smaller copies are the light that spills around what is drawn.
  t.generateMipmaps = true;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  return t;
}

/** One frame of the hologram, between the top of the sphere and its place on the page. */
function project(
  dt: number,
  frame: {
    uniforms: Uniforms;
    projection: Projection;
    picture: THREE.Texture | null;
    aspect: number;
    gl: THREE.WebGLRenderer;
    beam: THREE.Object3D | null;
    pane: THREE.Object3D | null;
    pointer: THREE.Vector2;
  },
) {
  const { uniforms: u, projection: p, picture, aspect, gl, beam, pane, pointer } = frame;
  if (!beam || !pane || !picture) return;
  p.step(dt);
  const view = gl.domElement.getBoundingClientRect();
  const box = p.on ? p.box?.getBoundingClientRect() : undefined;
  beam.visible = pane.visible = !!box && box.height > 1 && view.height > 0;
  if (!box || !beam.visible) return;
  if (p.fresh) {
    p.fresh = false;
    picture.needsUpdate = true;
  }
  u.uPicture.value = picture;
  u.uClock.value += dt;
  u.uForm.value = p.form;
  u.uBeam.value = p.beam;
  u.uPale.value = p.pale;
  // Half the view is 1 high, as for the sphere.
  const x = (((box.left + box.width / 2 - view.left) / view.width) * 2 - 1) * aspect;
  const y = 1 - ((box.top + box.height / 2 - view.top) / view.height) * 2;
  const [w, h] = [box.width / view.height, box.height / view.height];
  const t = u.uClock.value;
  pane.position.set(x, y + 0.004 * Math.sin(t * 0.9), 0.02);
  pane.scale.set(w, h, w);
  pane.rotation.set(-0.05 + 0.04 * pointer.y, 0.09 * Math.sin(t * 0.45) + 0.1 * pointer.x, 0);
  const from = u.uOrb.value.y;
  const to = y + h * 0.35;
  beam.position.set(x, (from + to) / 2, -0.01);
  beam.scale.set(w * 0.98, Math.max(0.001, (to - from) / 2), 1);
}

/** The colours of the theme. */
function paint(u: Uniforms, theme: SphereTheme) {
  const pal = palettes[theme];
  [u.uBase0, u.uBase1, u.uBase2, u.uBase3].forEach((c, i) => c.value.fromArray([...pal.base[i]!]));
  u.uLine.value.fromArray([...pal.line]);
  u.uMajor.value.fromArray([...pal.major]);
  u.uHigh.value.fromArray([...pal.high]);
  u.uRim.value.fromArray([...pal.rim]);
  u.uDotHsl.value.fromArray([...pal.dotHsl]);
  u.uBackground.value.fromArray([...pal.background]);
  u.uThread.value.fromArray([...pal.thread]);
  u.uThreadAlpha.value = pal.threadAlpha;
  u.uLight.value = theme === "light" ? 1 : 0;
}

interface Frame {
  uniforms: Uniforms;
  states: THREE.DataTexture;
  motion: Motion;
  planets: Planet[];
  target: SphereTarget;
  stateColor: [number, number, number];
  /** The request on screen is private. */
  veiled: boolean;
  still: boolean;
  aspect: number;
  gl: THREE.WebGLRenderer;
  box: DOMRect | undefined;
  spin: OrbSpin;
  turned: THREE.Object3D | null;
  ball: THREE.Object3D | null;
  halo: THREE.Object3D | null;
  comet: THREE.Object3D | null;
  icon: THREE.Object3D | null;
}

/** One frame: three.js objects are moved in place, never through React state. */
function advance(dt: number, frame: Frame) {
  const { uniforms: u, states, motion, planets, target, stateColor, still, aspect, gl, box } = frame;
  const ease = still ? 1 : 1 - Math.exp(-dt * 3);
  motion.step(dt);

  // The sphere sits where its button is.
  const view = gl.domElement.getBoundingClientRect();
  if (box && view.height > 0) {
    const x = ((box.left + box.width / 2 - view.left) / view.width) * 2 - 1;
    const y = 1 - ((box.top + box.height / 2 - view.top) / view.height) * 2;
    u.uOrb.value.set(x * aspect, y, 0);
    // The outline of a ball seen from near is a little larger than its radius.
    const seen = ((box.height / view.height) * 0.97) / DISTANCE;
    const radius = (DISTANCE * seen) / Math.sqrt(1 + seen * seen);
    frame.turned?.position.copy(u.uOrb.value);
    frame.turned?.scale.setScalar(radius);
    frame.halo?.position.set(u.uOrb.value.x, u.uOrb.value.y, -0.02);
    frame.halo?.scale.setScalar(radius * 3.2);
    frame.icon?.position.copy(u.uOrb.value);
    frame.icon?.scale.setScalar(radius);
  }
  u.uAspect.value = aspect;
  u.uFit.value = fit(aspect);
  u.uPixelRatio.value = gl.getPixelRatio();
  const p = u.uParallax.value;
  p.x += ((still ? 0 : -motion.pointer.x) - p.x) * ease * 0.5;
  p.y += ((still ? 0 : motion.pointer.y) - p.y) * ease * 0.5;

  u.uTime.value += still ? 0 : dt * (0.6 + u.uEnergy.value);
  u.uReveal.value = still ? 1 : Math.min(1, u.uReveal.value + (motion.ready ? dt / 1.4 : 0));
  u.uEnergy.value += (target.energy - u.uEnergy.value) * ease;
  u.uPulse.value += (target.pulse - u.uPulse.value) * ease;
  u.uDim.value += (target.dim - u.uDim.value) * ease;
  // A breathing state swells and fades its colour over about 3.5 seconds, never a blink.
  const swell =
    still || !target.breathe ? 1 : 1 - target.breathe * 0.5 * (1 + Math.sin(performance.now() * 0.0018));
  u.uStateMix.value += (target.stateMix * swell - u.uStateMix.value) * ease;
  u.uStrength.value += ((target.dim > 0 ? 0.25 : 0.85 + 0.35 * target.stateMix) - u.uStrength.value) * ease;
  u.uVeil.value += ((frame.veiled ? 1 : 0) - u.uVeil.value) * ease;
  if (frame.icon) {
    frame.icon.visible = u.uVeil.value > 0.02;
    // It turns its head a little, and stays readable.
    const t = still ? 0 : u.uTime.value;
    frame.icon.rotation.set(0.07 * Math.sin(t * 0.7), 0.3 * Math.sin(t * 0.5), 0.03 * Math.sin(t * 0.9));
  }
  u.uFlash.value = still ? 0 : motion.flash;
  const c = u.uState.value;
  c.r += (stateColor[0] - c.r) * ease;
  c.g += (stateColor[1] - c.g) * ease;
  c.b += (stateColor[2] - c.b) * ease;

  frame.spin.update(dt);
  frame.turned?.quaternion.fromArray(frame.spin.orientation);
  if (frame.ball && !still) frame.ball.rotation.y += dt * target.spin;

  // A message on its way from the composer to the sphere.
  if (frame.comet && box) {
    const t = motion.sent === null ? 1 : (motion.sent += dt) / 0.55;
    frame.comet.visible = t < 1 && !still;
    if (t >= 1 && motion.sent !== null) {
      motion.sent = null;
      motion.flash = 1;
    }
    const from = -1 + (2 * composerHeight()) / Math.max(1, view.height);
    frame.comet.position.set(
      u.uOrb.value.x,
      from + (u.uOrb.value.y - box.height / view.height - from) * t * t,
      0.3,
    );
  }

  const data = states.image.data as Float32Array;
  planets.forEach((planet, i) => {
    const l = motion.lives.get(planet.id);
    if (l) data.set([l.birth, l.glow, l.signal, 0], i * 4);
  });
  states.needsUpdate = true;
  u.uStates.value = states;
}

function composerHeight() {
  return Number.parseFloat(document.documentElement.style.getPropertyValue("--composer-height")) || 0;
}

/** Drives `invalidate()`: at rest at a low rate, at full rate while something moves. */
function FrameDriver({
  active,
  motion,
  spin,
  orb,
  projection,
  changes,
}: {
  active: boolean;
  motion: Motion;
  projection: Projection;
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
      const wait =
        motion.busy || projection.moving || spin.current.moving || moving ? 0 : 1000 / REST_FPS - 4;
      if (now - last < wait) return;
      place = at;
      turned = spin.current.orientation;
      last = now;
      invalidate();
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [active, invalidate, motion, spin, orb, projection]);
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
  const [motion] = useState(() => new Motion());
  const [visible, setVisible] = useState(true);
  const { reducedMotion } = props;

  useEffect(() => {
    const onVisibility = () => setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  useEffect(
    () =>
      onUniverseSignal((s) => {
        if (s.type === "sent") motion.sent = 0;
        else if (s.type === "recalled") motion.call(s.ids, reducedMotion);
      }),
    [motion, reducedMotion],
  );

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
      <Scene {...props} motion={motion} />
      <FrameDriver
        active={visible && !props.paused && !reducedMotion}
        motion={motion}
        spin={props.spin}
        orb={props.orb}
        projection={props.projection}
        changes={[props.state, props.theme, props.planets, reducedMotion]}
      />
    </Canvas>
  );
}
