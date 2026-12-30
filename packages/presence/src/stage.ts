/**
 * The scene of the home screen, in plain three.js: the presence sphere, the universe of what Bragnan
 * knows behind it, and the hologram above it. The web app gives it a canvas of the page
 * (components/universe/UniverseCanvas.tsx), the phone app a view of its own
 * (src/presence/Universe.tsx): both only say what to show, and where the sphere is on the screen.
 */
import * as THREE from "three";
import { beamFragment, beamVertex, paneFragment, paneVertex } from "./hologram/light";
import type { Box, Projection } from "./hologram/projection";
import { markGeometry } from "./mark";
import type { OrbSpin } from "./orbSpin";
import { fragmentShader, markFragmentShader, markVertexShader, vertexShader } from "./sphereShaders";
import {
  hex,
  paletteOf,
  sphereTargets,
  stateColor,
  type PresenceState,
  type Private,
  type SphereTheme,
} from "./states";
import { fit, randoms, type Planet, type Thread, type UniverseSignal } from "./universe";
import { turnOf, type Tint } from "./tint";
import * as shaders from "./universeShaders";

export const FOV = 40;
const TAN = Math.tan((FOV * Math.PI) / 360);
/** From the camera to the plane of the sphere: half the view is 1 unit high there. */
export const DISTANCE = 1 / TAN;
/** Pictures per second when nothing hurries. */
export const REST_FPS = 30;
const SEGMENTS = 22;
const DUST = 420;
const BIRTH_SECONDS = 2.4;
const SIGNAL_SECONDS = 1.1;
/** From one beat of the colour to the next: far under the three flashes a second that can harm. */
export const BEAT_SECONDS = 1.8;

/** The planet at a point of the screen, and where its name goes. */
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
    uDust: { value: new THREE.Vector4() },
    // On a light page things are matter rather than light: reflections, shadows, plain colours.
    uPlanet: { value: new THREE.Vector4() },
    uVivid: { value: 1 },
    uGloss: { value: 0 },
    uGlass: { value: 0 },
    uShadow: { value: new THREE.Vector4() },
    uHalo: { value: 1 },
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
    uDotHue: { value: 250 },
    // The hologram.
    uPicture: { value: null } as Uniform<THREE.Texture | null>,
    uClock: { value: 0 },
    uForm: { value: 0 },
    // Its middle and half its size, in shares of half the view: planets make room there.
    uPane: { value: new THREE.Vector4(0, 0, 0.001, 0.001) },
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

/** `turn`: how far their hues go with the colour of the sphere. */
function planetGeometry(planets: Planet[], turn = 0) {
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
    const hue = p.hue + turn;
    c.setHSL((hue % 360) / 360, 0.52, 0.62, THREE.LinearSRGBColorSpace).toArray(color, i * 3);
    c.setHSL(((((hue + p.accent) % 360) + 360) / 360) % 1, 0.6, 0.78, THREE.LinearSRGBColorSpace).toArray(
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

/** Every material reads the same uniforms. */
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

/** The colours of the theme, in the one the person chose. */
function paint(u: Uniforms, theme: SphereTheme, tint: Tint | null) {
  const pal = paletteOf(theme, tint);
  [u.uBase0, u.uBase1, u.uBase2, u.uBase3].forEach((c, i) => c.value.fromArray([...pal.base[i]!]));
  u.uLine.value.fromArray([...pal.line]);
  u.uMajor.value.fromArray([...pal.major]);
  u.uHigh.value.fromArray([...pal.high]);
  u.uRim.value.fromArray([...pal.rim]);
  u.uDotHsl.value.fromArray([...pal.dotHsl]);
  u.uDotHue.value = pal.dotHue;
  u.uBackground.value.fromArray([...pal.background]);
  u.uThread.value.fromArray([...pal.thread]);
  u.uThreadAlpha.value = pal.threadAlpha;
  u.uDust.value.fromArray([...pal.dust]);
  u.uPlanet.value.fromArray([...pal.planet]);
  u.uVivid.value = pal.vivid;
  u.uGloss.value = pal.gloss;
  u.uGlass.value = pal.glass;
  u.uShadow.value.fromArray([...pal.shadow]);
  u.uHalo.value = pal.halo;
  u.uLight.value = theme === "light" ? 1 : 0;
}

/** The drawing of the hologram, on its way to the light. */
export interface Picture {
  texture: THREE.Texture;
  /** What is drawn has changed. */
  refresh(): void;
}

/** What to show; only what is given changes. */
export interface Shown {
  state?: PresenceState;
  theme?: SphereTheme;
  /** The colour the person chose; `null`: the violet. */
  tint?: Tint | null;
  /** The request on screen is private: the sphere closes around the icon that says how. */
  mark?: Private | null;
  /** Nothing moves by itself (reduced motion). */
  still?: boolean;
}

/** Where everything is at this frame, in pixels of the screen. */
export interface Place {
  view: Box;
  /** The square the sphere fills. */
  orb: Box | undefined;
  /** The height of the composer: a message leaves from there. */
  composer: number;
  pixelRatio: number;
}

export class Stage {
  /** Everything there is to draw. */
  readonly root = new THREE.Group();
  readonly motion = new Motion();
  private readonly uniforms = makeUniforms();
  private readonly materials = makeMaterials(this.uniforms);
  private planets: Planet[] = [];
  private states = statesOf(0);
  private state: PresenceState = "idle";
  private theme: SphereTheme = "dark";
  private tint: Tint | null = null;
  private stateColor = hex(stateColor("dark", "violet"));
  private veiled = false;
  private mark: Private | null = null;
  private still = false;
  /** Beats since the state that beats began. */
  private beat = 0;
  private readonly plane = new THREE.PlaneGeometry(2, 2);
  private readonly dust = new THREE.Points(dustGeometry(), this.materials.dust);
  private readonly threads = new THREE.LineSegments(threadGeometry([], []), this.materials.threads);
  private readonly planetsMesh = new THREE.Mesh<THREE.BufferGeometry>(
    planetGeometry([]),
    this.materials.planets,
  );
  private readonly sparks = new THREE.Mesh<THREE.BufferGeometry>(
    this.planetsMesh.geometry,
    this.materials.sparks,
  );
  private readonly halo = new THREE.Mesh(this.plane, this.materials.halo);
  private readonly beam = new THREE.Mesh(this.plane, this.materials.beam);
  private readonly pane = new THREE.Mesh(new THREE.PlaneGeometry(2, 2, 24, 1), this.materials.pane);
  private readonly turned = new THREE.Group();
  private readonly ball: THREE.Mesh;
  private readonly icon = new THREE.Mesh<THREE.BufferGeometry>(
    new THREE.BufferGeometry(),
    this.materials.icon,
  );
  private readonly comet = new THREE.Mesh(this.plane, this.materials.comet);

  constructor(
    private readonly spin: OrbSpin,
    private readonly projection: Projection,
    private readonly picture: Picture | null,
    /** How finely the ball is cut. */
    detail = 48,
  ) {
    this.ball = new THREE.Mesh(new THREE.IcosahedronGeometry(1, detail), this.materials.ball);
    this.ball.rotation.set(0.35, 0, 0.12);
    this.turned.add(this.ball);
    this.comet.scale.set(0.05, 0.11, 1);
    // From the back to the front.
    const order: [THREE.Object3D, number][] = [
      [this.dust, 0],
      [this.threads, 1],
      [this.planetsMesh, 2],
      [this.sparks, 3],
      [this.halo, 4],
      [this.ball, 5],
      [this.beam, 5],
      [this.pane, 6],
      [this.icon, 6],
      [this.comet, 7],
    ];
    for (const [object, rank] of order) object.renderOrder = rank;
    // Their places are worked out by the shaders: three.js cannot tell what is out of sight.
    for (const o of [this.dust, this.threads, this.planetsMesh, this.sparks]) o.frustumCulled = false;
    for (const o of [this.beam, this.pane, this.icon, this.comet]) o.visible = false;
    this.root.add(
      this.dust,
      this.threads,
      this.planetsMesh,
      this.sparks,
      this.halo,
      this.beam,
      this.pane,
      this.turned,
      this.icon,
      this.comet,
    );
    paint(this.uniforms, this.theme, this.tint);
  }

  show(what: Shown) {
    if (what.still !== undefined) this.still = what.still;
    const { theme = this.theme, tint = this.tint } = what;
    const turned = tint?.hue !== this.tint?.hue || tint?.chroma !== this.tint?.chroma;
    if (turned || theme !== this.theme) {
      this.theme = theme;
      this.tint = tint;
      paint(this.uniforms, theme, tint);
    }
    if (turned) this.dress();
    if (what.theme || turned) this.projection.ink(theme, tint);
    if (what.state) this.state = what.state;
    this.stateColor = hex(stateColor(this.theme, sphereTargets[this.state].state, this.tint));
    if (what.mark !== undefined) {
      this.veiled = what.mark !== null;
      // The last one stays while the sphere opens again.
      if (what.mark && what.mark !== this.mark) {
        this.mark = what.mark;
        this.icon.geometry.dispose();
        this.icon.geometry = markGeometry(what.mark);
      }
    }
  }

  /** The planets that are there, in their colours. */
  private dress() {
    this.planetsMesh.geometry.dispose();
    this.planetsMesh.geometry = this.sparks.geometry = planetGeometry(this.planets, turnOf(this.tint));
  }

  /** What Bragnan knows. `ready`: it was loaded, what appears from now on is new. */
  know(planets: Planet[], threads: Thread[], ready: boolean) {
    this.planets = planets;
    this.dress();
    this.threads.geometry.dispose();
    this.threads.geometry = threadGeometry(planets, threads);
    this.states.dispose();
    this.states = statesOf(planets.length);
    this.motion.settle(planets, ready, this.still);
  }

  signal(s: UniverseSignal) {
    if (s.type === "sent") this.motion.sent = 0;
    else if (s.type === "recalled") this.motion.call(s.ids, this.still);
  }

  /** Something moves that deserves every frame the screen can show. */
  get busy(): boolean {
    return this.motion.busy || this.projection.moving || this.spin.moving;
  }

  /** The planet at a point of the screen. */
  at(x: number, y: number, view: Box): ReturnType<Projector> {
    let best: ReturnType<Projector> = null;
    let nearest = Infinity;
    for (const p of this.planets) {
      const px = view.left + ((p.u + 1) / 2) * view.width;
      const py = view.top + ((1 - p.v) / 2) * view.height;
      const radius = (p.size * fit(view.width / view.height) * (1 - 0.58 * p.depth) * view.height) / 2;
      const d = Math.hypot(px - x, py - y) - radius;
      if (d < 12 && d < nearest) {
        nearest = d;
        best = { planet: p, x: px, y: py, radius };
      }
    }
    return best;
  }

  /** One frame, `delta` seconds after the last: everything is moved in place. */
  frame(delta: number, at: Place) {
    const dt = Math.min(delta, 0.1);
    this.advance(dt, at);
    if (!this.still) this.project(dt, at.view);
  }

  private advance(dt: number, at: Place) {
    const { uniforms: u, states, motion, planets, stateColor, still } = this;
    const { view, orb: box } = at;
    const target = sphereTargets[this.state];
    const aspect = view.width / Math.max(1, view.height);
    const ease = still ? 1 : 1 - Math.exp(-dt * 3);
    motion.step(dt);

    // The sphere sits where its button is.
    if (box && view.height > 0) {
      const x = ((box.left + box.width / 2 - view.left) / view.width) * 2 - 1;
      const y = 1 - ((box.top + box.height / 2 - view.top) / view.height) * 2;
      u.uOrb.value.set(x * aspect, y, 0);
      // The outline of a ball seen from near is a little larger than its radius.
      const seen = ((box.height / view.height) * 0.97) / DISTANCE;
      const radius = (DISTANCE * seen) / Math.sqrt(1 + seen * seen);
      this.turned.position.copy(u.uOrb.value);
      this.turned.scale.setScalar(radius);
      this.halo.position.set(u.uOrb.value.x, u.uOrb.value.y, -0.02);
      this.halo.scale.setScalar(radius * 3.2);
      this.icon.position.copy(u.uOrb.value);
      this.icon.scale.setScalar(radius);
    }
    u.uAspect.value = aspect;
    u.uFit.value = fit(aspect);
    u.uPixelRatio.value = at.pixelRatio;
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
    this.beat = target.beats && !still ? this.beat + dt / BEAT_SECONDS : 0;
    // From 0 to 1 and back, beginning at its brightest.
    const lit = 0.5 + 0.5 * Math.cos(this.beat * 2 * Math.PI);
    // Followed closely: eased as slowly as the rest, a beat would hardly be seen.
    const close = target.beats ? 1 - Math.exp(-dt * 9) : ease;
    const mix = target.stateMix * swell * (0.35 + 0.65 * lit);
    u.uStateMix.value += (mix - u.uStateMix.value) * close;
    const strength = target.dim > 0 ? 0.25 : 0.85 + 0.35 * target.stateMix;
    // The light around the sphere goes from half to half as much again.
    const light = target.beats && !still ? strength * (0.5 + lit) : strength;
    u.uStrength.value += (light - u.uStrength.value) * close;
    u.uVeil.value += ((this.veiled ? 1 : 0) - u.uVeil.value) * ease;
    this.icon.visible = u.uVeil.value > 0.02;
    // It turns its head a little, and stays readable.
    const head = still ? 0 : u.uTime.value;
    this.icon.rotation.set(
      0.07 * Math.sin(head * 0.7),
      0.3 * Math.sin(head * 0.5),
      0.03 * Math.sin(head * 0.9),
    );
    u.uFlash.value = still ? 0 : motion.flash;
    const c = u.uState.value;
    c.r += (stateColor[0] - c.r) * ease;
    c.g += (stateColor[1] - c.g) * ease;
    c.b += (stateColor[2] - c.b) * ease;

    this.spin.update(dt);
    this.turned.quaternion.fromArray(this.spin.orientation);
    if (!still) this.ball.rotation.y += dt * target.spin;

    // A message on its way from the composer to the sphere.
    if (box) {
      const t = motion.sent === null ? 1 : (motion.sent += dt) / 0.55;
      this.comet.visible = t < 1 && !still;
      if (t >= 1 && motion.sent !== null) {
        motion.sent = null;
        motion.flash = 1;
      }
      const from = -1 + (2 * at.composer) / Math.max(1, view.height);
      this.comet.position.set(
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

  /** The hologram, between the top of the sphere and its place on the screen. */
  private project(dt: number, view: Box) {
    const { uniforms: u, projection: p, picture, beam, pane } = this;
    const { pointer } = this.motion;
    if (!picture) return;
    const aspect = view.width / Math.max(1, view.height);
    p.step(dt);
    const box = p.on ? p.box?.getBoundingClientRect() : undefined;
    beam.visible = pane.visible = !!box && box.height > 1 && view.height > 0;
    if (!box || !beam.visible) return;
    if (p.fresh) {
      p.fresh = false;
      picture.refresh();
    }
    u.uPane.value.set(
      ((box.left + box.width / 2 - view.left) / view.width) * 2 - 1,
      1 - ((box.top + box.height / 2 - view.top) / view.height) * 2,
      box.width / view.width,
      box.height / view.height,
    );
    u.uPicture.value = picture.texture;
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

  dispose() {
    for (const m of Object.values(this.materials)) m.dispose();
    this.root.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
    this.states.dispose();
    this.picture?.texture.dispose();
  }
}

/** What each planet is going through, read by the shaders: four numbers per planet. */
function statesOf(count: number) {
  const n = Math.max(1, count);
  return new THREE.DataTexture(new Float32Array(n * 4), n, 1, THREE.RGBAFormat, THREE.FloatType);
}
