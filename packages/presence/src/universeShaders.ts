// GLSL for the universe behind the presence sphere, written for this project. Apache-2.0.
//
// Every planet is one instance of a flat square shaded as a ball, so hundreds cost one draw call.
// Depth is suggested the cheap way: far planets have softer edges, less contrast and a colour
// closer to the background, instead of a blur over the whole picture. The state of each planet
// (how far it has come out of the sphere, how lit it is, where the signal on its thread is) lives
// in a small texture read by the planets, their threads and the sparks that travel on them.

/** Shared by the planets, the threads and the sparks. */
const place = /* glsl */ `
uniform float uTime;
uniform float uDistance;   // camera to the plane of the sphere
uniform float uTan;        // tan(fov / 2)
uniform float uAspect;
uniform float uFit;         // scale of the planets for this shape of screen
uniform vec2 uParallax;
uniform vec3 uOrb;         // centre of the sphere
uniform float uReveal;     // 0..1 when the universe first appears
uniform sampler2D uStates; // x: birth, y: light, z: signal on the thread

const float NEAR = 1.2;
const float FAR = 13.0;

vec4 stateOf(int index) { return texelFetch(uStates, ivec2(index, 0), 0); }

/** From a place in the view (shares of its half size, depth 0..1) to the scene. */
vec3 settled(vec3 p, float seed) {
  float z = -mix(NEAR, FAR, p.z);
  float halfH = uTan * (uDistance - z);
  vec3 at = vec3(p.x * halfH * uAspect, p.y * halfH, z);
  // A slow float around its place, and a little more movement for what is near.
  at.xy += 0.012 * halfH * vec2(sin(uTime * 0.21 + seed * 40.0), cos(uTime * 0.17 + seed * 70.0));
  at.xy += uParallax * mix(0.10, 0.035, p.z) * halfH;
  return at;
}

/** The thread from a to b hangs a little to one side. */
vec3 along(vec3 a, vec3 b, float seed, float t) {
  vec3 mid = mix(a, b, 0.5);
  vec2 d = b.xy - a.xy;
  mid.xy += vec2(-d.y, d.x) * (seed - 0.5) * 0.34;
  return mix(mix(a, mid, t), mix(mid, b, t), t);
}

/** Where a planet is now: on its way from the sphere while it is born. */
vec3 placed(vec3 p, float seed, float birth) {
  vec3 at = settled(p, seed);
  if (birth >= 1.0) return at;
  float t = 1.0 - pow(1.0 - clamp(birth, 0.0, 1.0), 3.0);
  return along(uOrb, at, seed, t);
}
`;

export const planetVertex = /* glsl */ `
attribute vec3 aPlace;
attribute vec4 aLook;   // size, seed, texture, index
attribute vec3 aColor;
attribute vec3 aAccent;
uniform vec4 uPane;        // where the hologram is
uniform float uForm;
varying vec2 vUv;
varying vec3 vColor;
varying vec3 vAccent;
varying vec3 vLight;
varying float vDepth;
varying float vSeed;
varying float vTexture;
varying float vGlow;
varying float vPresence;
varying float vSoft;
${place}
void main() {
  vec4 state = stateOf(int(aLook.w + 0.5));
  vec3 at = placed(aPlace, aLook.y, state.x);
  float halfH = uTan * (uDistance - at.z);
  // Grows as it leaves the sphere; swells a little when lit. Sizes are given for the near plane.
  float size = aLook.x * halfH / (uTan * uDistance) * mix(1.0, 0.42, aPlace.z);
  // A narrow screen holds as many planets in less room.
  size *= uFit;
  size *= smoothstep(0.0, 0.7, state.x) * (1.0 + 0.16 * state.y);
  vUv = position.xy * 2.6;
  vColor = aColor;
  vAccent = aAccent;
  vDepth = aPlace.z;
  vSeed = aLook.y;
  vTexture = aLook.z;
  vGlow = state.y + (1.0 - smoothstep(0.6, 1.0, state.x)) * 0.9;
  // What is behind the hologram fades, so that one sees what it shows.
  vec4 seen = projectionMatrix * viewMatrix * vec4(at, 1.0);
  vec2 radius = size / halfH * vec2(1.0 / uAspect, 1.0);
  vec2 off = abs(seen.xy / seen.w - uPane.xy) / (uPane.zw + radius);
  vPresence = uReveal * (1.0 - 0.9 * uForm * (1.0 - smoothstep(0.8, 1.1, max(off.x, off.y))));
  vSoft = mix(0.06, 0.5, aPlace.z);
  // The sphere is their sun.
  vec3 toOrb = uOrb - at;
  vLight = normalize(vec3(toOrb.xy, length(toOrb.xy) * 0.55 + 0.2));
  gl_Position = projectionMatrix * viewMatrix * vec4(at + vec3(position.xy * 2.6 * size, 0.0), 1.0);
}
`;

export const planetFragment = /* glsl */ `
uniform float uTime;
uniform vec3 uBackground;
uniform vec4 uPlanet;      // light everywhere, light of the sphere, air in front of near and of far ones
uniform float uVivid;      // how plain the colours are
uniform float uGloss;      // a reflection, as on a marble
uniform vec4 uShadow;      // colour and strength of the shadow below
varying vec2 vUv;
varying vec3 vColor;
varying vec3 vAccent;
varying vec3 vLight;
varying float vDepth;
varying float vSeed;
varying float vTexture;
varying float vGlow;
varying float vPresence;
varying float vSoft;

float hash(vec3 p) { return fract(sin(dot(p, vec3(127.1, 311.7, 74.7))) * 43758.5453); }
float noise(vec3 x) {
  vec3 i = floor(x), f = fract(x);
  f = f * f * (3.0 - 2.0 * f);
  return mix(mix(mix(hash(i), hash(i + vec3(1,0,0)), f.x), mix(hash(i + vec3(0,1,0)), hash(i + vec3(1,1,0)), f.x), f.y),
             mix(mix(hash(i + vec3(0,0,1)), hash(i + vec3(1,0,1)), f.x), mix(hash(i + vec3(0,1,1)), hash(i + vec3(1,1,1)), f.x), f.y), f.z);
}

/** How much of the second colour shows at q, on the surface number "kind". */
float surface(float kind, vec3 q, float seed) {
  if (kind < 0.5) return smoothstep(-0.6, 0.8, q.y);                                   // a gradient
  if (kind < 1.5) return 0.5 + 0.5 * sin(q.y * (7.0 + 5.0 * seed) + 1.6 * noise(q * 2.4)); // bands
  if (kind < 2.5) return smoothstep(0.42, 0.62, noise(q * (2.2 + seed) + seed * 20.0)); // lands
  if (kind < 3.5) return abs(fract(q.y * 4.5 + 0.25 * sin(atan(q.z, q.x) * 3.0)) - 0.5) < 0.09 ? 1.0 : 0.0; // contour lines, like the sphere
  return smoothstep(0.66, 0.8, noise(q * 7.0 + seed * 30.0));                          // speckles
}

void main() {
  float r = length(vUv);
  if (r > 1.3 + 1.3 * step(0.001, vGlow + uShadow.a)) discard;
  float body = 1.0 - smoothstep(1.0 - vSoft, 1.0 + vSoft * 0.55, r);

  vec3 n = vec3(vUv, sqrt(max(0.0, 1.0 - r * r)));
  float turn = uTime * (0.05 + 0.08 * vSeed) + vSeed * 6.28;
  float tilt = (vSeed - 0.5) * 1.1;
  vec3 q = vec3(n.x * cos(tilt) - n.y * sin(tilt), n.x * sin(tilt) + n.y * cos(tilt), n.z);
  q = vec3(q.x * cos(turn) - q.z * sin(turn), q.y, q.x * sin(turn) + q.z * cos(turn));
  float second = surface(vTexture, q, vSeed) * mix(0.75, 0.25, vDepth);

  vec3 col = mix(vColor, vAccent, second);
  col = max(mix(vec3(dot(col, vec3(0.299, 0.587, 0.114))), col, uVivid), 0.0);
  // With a reflection, the light comes from above, as that of the day.
  vec3 day = normalize(vec3(-0.42, 0.62, 0.66));
  float lit = max(dot(n, normalize(mix(vLight, day, min(uGloss, 1.0) * 0.8))), 0.0);
  col *= uPlanet.x + uPlanet.y * lit;
  col = mix(col, vec3(1.0), uGloss * (0.75 * pow(max(dot(n, day), 0.0), 26.0) + 0.22 * pow(1.0 - n.z, 3.0)) * (1.0 - 0.7 * vDepth));
  col += vGlow * (vColor * 0.45 + 0.12);
  // Air between us and it.
  col = mix(col, uBackground, (uPlanet.z + uPlanet.w * vDepth) * (1.0 - 0.6 * min(vGlow, 1.0)));

  float halo = vGlow * 0.55 * exp(-2.6 * max(0.0, r - 0.75)) * (1.0 - smoothstep(1.6, 2.5, r));
  float alpha = body + (1.0 - body) * halo;
  vec3 shown = (col * body + vColor * (1.0 - body) * halo) / max(alpha, 1e-3);
  float below = uShadow.a * (1.0 - 0.6 * vDepth) * (1.0 - smoothstep(0.35, 1.75, length((vUv - vec2(0.22, -0.52)) * vec2(1.0, 1.15))));
  float over = alpha + below * (1.0 - alpha);
  shown = mix(uShadow.rgb * 0.5 + vColor * 0.35, shown, alpha / max(over, 1e-3));
  alpha = over * vPresence * mix(0.96, 0.72, vDepth);
  gl_FragColor = vec4(shown, alpha);
}
`;

export const threadVertex = /* glsl */ `
attribute float aT;
attribute vec3 aFrom;     // unused for the threads of the sphere
attribute vec3 aTo;
attribute vec4 aSeeds;    // seed of "from", seed of "to", seed of the thread, strength
attribute vec2 aIndex;    // "from" (-1 for the sphere), "to"
varying float vT;
varying float vAlpha;
varying float vGlow;
varying float vSignal;
${place}
void main() {
  vec4 to = stateOf(int(aIndex.y + 0.5));
  vec3 b = placed(aTo, aSeeds.y, to.x);
  bool orb = aIndex.x < -0.5;
  vec4 from = orb ? vec4(1.0, 0.0, 0.0, 0.0) : stateOf(int(aIndex.x + 0.5));
  vec3 a = orb ? uOrb : placed(aFrom, aSeeds.x, from.x);
  vT = aT;
  // Threads of the sphere fade in away from it, so that they never make a star around it.
  float depth = orb ? aTo.z : 0.5 * (aFrom.z + aTo.z);
  vAlpha = aSeeds.w * mix(1.0, 0.35, depth) * (orb ? smoothstep(0.0, 0.5, aT) : 0.8) * uReveal;
  vAlpha *= min(smoothstep(0.5, 1.0, from.x), smoothstep(0.1, 0.6, to.x));
  vGlow = orb ? to.y : min(from.y, to.y);
  vSignal = orb ? to.z : 0.0;
  gl_Position = projectionMatrix * viewMatrix * vec4(along(a, b, aSeeds.z, aT), 1.0);
}
`;

export const threadFragment = /* glsl */ `
uniform vec3 uThread;
uniform vec3 uState;
uniform float uThreadAlpha;
varying float vT;
varying float vAlpha;
varying float vGlow;
varying float vSignal;
void main() {
  float tail = vSignal > 0.0 ? exp(-9.0 * max(0.0, vSignal - vT)) * step(vT, vSignal) : 0.0;
  float a = uThreadAlpha * vAlpha * (1.0 + 2.4 * vGlow) + 0.75 * tail;
  gl_FragColor = vec4(mix(uThread, uState, clamp(vGlow + tail, 0.0, 1.0)), min(a, 0.9));
}
`;

/** The light that travels on a thread when its planet is called. */
export const sparkVertex = /* glsl */ `
attribute vec3 aPlace;
attribute vec4 aLook;
varying vec2 vUv;
varying float vAlpha;
${place}
void main() {
  vec4 state = stateOf(int(aLook.w + 0.5));
  vUv = position.xy * 2.0;
  vAlpha = smoothstep(0.0, 0.08, state.z) * (1.0 - smoothstep(0.92, 1.0, state.z));
  vec3 at = along(uOrb, placed(aPlace, aLook.y, state.x), aLook.y, state.z);
  at.z += 0.05;
  float size = 0.03 * (uDistance - at.z) / uDistance;
  gl_Position = vAlpha > 0.0
    ? projectionMatrix * viewMatrix * vec4(at + vec3(vUv * size, 0.0), 1.0)
    : vec4(2.0, 2.0, 2.0, 1.0);
}
`;

export const glowFragment = /* glsl */ `
uniform vec3 uState;
varying vec2 vUv;
varying float vAlpha;
void main() {
  float r = length(vUv);
  float core = exp(-18.0 * r * r);
  float a = (core + 0.5 * exp(-4.5 * r)) * (1.0 - smoothstep(0.7, 1.0, r));
  gl_FragColor = vec4(mix(uState, vec3(1.0), core * 0.7), a * vAlpha);
}
`;

/** A message on its way to the sphere. */
export const cometVertex = /* glsl */ `
varying vec2 vUv;
varying float vAlpha;
void main() {
  vUv = position.xy;
  vAlpha = 1.0;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`;

/** The light around the sphere, in the colour of what it is doing. */
export const haloVertex = /* glsl */ `
varying vec2 vUv;
void main() {
  vUv = position.xy;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`;

export const haloFragment = /* glsl */ `
uniform vec3 uState;
uniform float uHalo;
uniform vec4 uShadow;
uniform float uFlash;
uniform float uStrength;
uniform float uTime;
varying vec2 vUv;
void main() {
  float r = length(vUv) * 3.2;       // 1 at the edge of the sphere
  float near = exp(-3.4 * max(0.0, r - 1.0));
  float wide = exp(-1.35 * max(0.0, r - 1.0));
  float breath = 1.0 + 0.06 * sin(uTime * 1.3);
  float a = (0.42 * near + 0.30 * wide) * breath * uStrength;
  a *= uHalo * (1.0 + 1.1 * uFlash);
  a *= 1.0 - smoothstep(2.2, 3.2, r);
  // A grain finer than one step of colour, so the fade shows no rings.
  a += (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5) / 200.0 * step(0.004, a);
  a = clamp(a, 0.0, 0.85);
  // The shadow of the sphere, below it.
  float below = uShadow.a * (1.0 - smoothstep(0.3, 1.95, length((vUv * 3.2 - vec2(0.16, -0.5)) * vec2(1.0, 1.1))));
  float over = a + below * (1.0 - a);
  gl_FragColor = vec4(mix(mix(uShadow.rgb, uState, 0.35), uState, a / max(over, 1e-3)), over);
}
`;

/** Dust: the universe is deep even when it is still empty. */
export const dustVertex = /* glsl */ `
attribute vec4 aDust;  // place, seed
varying float vAlpha;
uniform float uPixelRatio;
${place}
void main() {
  vec3 at = settled(aDust.xyz, aDust.w);
  gl_Position = projectionMatrix * viewMatrix * vec4(at, 1.0);
  gl_PointSize = uPixelRatio * mix(2.4, 1.0, aDust.z) * (0.6 + 0.8 * aDust.w);
  vAlpha = mix(0.6, 0.22, aDust.z) * (0.65 + 0.35 * sin(uTime * (0.3 + aDust.w) + aDust.w * 90.0));
}
`;

export const dustFragment = /* glsl */ `
uniform vec4 uDust;
varying float vAlpha;
void main() {
  float r = length(gl_PointCoord - 0.5) * 2.0;
  gl_FragColor = vec4(uDust.rgb, min(1.0, vAlpha * uDust.a) * (1.0 - smoothstep(0.4, 1.0, r)));
}
`;
