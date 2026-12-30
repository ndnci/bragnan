// Original GLSL for the Bragnan presence sphere, written for this project (no third-party shader
// source) after the look of the design reference (docs/assets/reference/bragnan-demo.html):
// a softly lit globe crossed by thin drifting contour lines (every fifth one teal) and a fine
// stipple of points whose brightness follows a travelling wave. Lines and points live in object
// space so they turn with the sphere; anti-aliasing uses screen-space derivatives. Apache-2.0.

const noise = /* glsl */ `
vec3 bragHash3(vec3 p) {
  p = vec3(dot(p, vec3(127.1, 311.7, 74.7)),
           dot(p, vec3(269.5, 183.3, 246.1)),
           dot(p, vec3(113.5, 271.9, 124.6)));
  return -1.0 + 2.0 * fract(sin(p) * 43758.5453123);
}

float bragNoise(vec3 x) {
  vec3 i = floor(x);
  vec3 f = fract(x);
  vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  float n000 = dot(bragHash3(i), f);
  float n100 = dot(bragHash3(i + vec3(1.0, 0.0, 0.0)), f - vec3(1.0, 0.0, 0.0));
  float n010 = dot(bragHash3(i + vec3(0.0, 1.0, 0.0)), f - vec3(0.0, 1.0, 0.0));
  float n110 = dot(bragHash3(i + vec3(1.0, 1.0, 0.0)), f - vec3(1.0, 1.0, 0.0));
  float n001 = dot(bragHash3(i + vec3(0.0, 0.0, 1.0)), f - vec3(0.0, 0.0, 1.0));
  float n101 = dot(bragHash3(i + vec3(1.0, 0.0, 1.0)), f - vec3(1.0, 0.0, 1.0));
  float n011 = dot(bragHash3(i + vec3(0.0, 1.0, 1.0)), f - vec3(0.0, 1.0, 1.0));
  float n111 = dot(bragHash3(i + vec3(1.0, 1.0, 1.0)), f - vec3(1.0, 1.0, 1.0));
  return mix(mix(mix(n000, n100, u.x), mix(n010, n110, u.x), u.y),
             mix(mix(n001, n101, u.x), mix(n011, n111, u.x), u.y), u.z);
}

float bragFbm(vec3 p) {
  float amp = 0.5;
  float sum = 0.0;
  for (int i = 0; i < 4; i++) {
    sum += amp * bragNoise(p);
    p = p * 2.03 + vec3(1.7, 9.2, 3.1);
    amp *= 0.5;
  }
  return sum;
}
`;

export const vertexShader = /* glsl */ `
uniform float uTime;
uniform float uEnergy;
uniform float uPulse;
varying vec3 vNormalW;
varying vec3 vPosO;
varying vec3 vViewDir;
${noise}
void main() {
  vec3 p = position;
  float n = bragNoise(normal * 2.0 + vec3(0.0, uTime * 0.2, 0.0));
  float breath = 0.016 * sin(uTime * 1.3);
  float disp = 0.03 * uEnergy * n + breath + uPulse * 0.02 * sin(uTime * 7.0 + p.y * 9.0);
  p += normal * disp;
  vPosO = normalize(position);
  vec4 world = modelMatrix * vec4(p, 1.0);
  vNormalW = normalize(mat3(modelMatrix) * normal);
  vViewDir = normalize(cameraPosition - world.xyz);
  gl_Position = projectionMatrix * viewMatrix * world;
}
`;

export const fragmentShader = /* glsl */ `
uniform float uTime;
uniform float uEnergy;
uniform float uDim;
uniform float uStateMix;
uniform vec3 uBase0;
uniform vec3 uBase1;
uniform vec3 uBase2;
uniform vec3 uBase3;
uniform vec4 uLine;   // rgb + alpha
uniform vec4 uMajor;  // rgb + alpha
uniform vec4 uHigh;   // rgb + alpha
uniform vec4 uRim;    // rgb + alpha
uniform vec3 uDotHsl; // saturation, base lightness, lightness range
uniform float uDotHue; // degrees
uniform vec3 uState;
uniform float uFlash;  // a message has just arrived
uniform float uVeil;   // a private request: smoked glass around its icon
uniform float uGlass;  // a polished ball in daylight: a clear reflection, and an edge that closes
varying vec3 vNormalW;
varying vec3 vPosO;
varying vec3 vViewDir;
${noise}

const float PI = 3.14159265;
const float LINES = 19.0;      // contour lines per hemisphere
const float LAT_SPAN = 1.16;   // latitude covered by the outermost line (radians)
const float DOT_CELLS = 17.0;  // stipple lattice density (~3600 points over the sphere)

vec3 hsl2rgb(vec3 c) {
  vec3 rgb = clamp(abs(mod(c.x * 6.0 + vec3(0.0, 4.0, 2.0), 6.0) - 3.0) - 1.0, 0.0, 1.0);
  return c.z + c.y * (rgb - 0.5) * (1.0 - abs(2.0 * c.z - 1.0));
}

vec3 hash33(vec3 p) {
  return fract(sin(vec3(dot(p, vec3(127.1, 311.7, 74.7)),
                        dot(p, vec3(269.5, 183.3, 246.1)),
                        dot(p, vec3(113.5, 271.9, 124.6)))) * 43758.5453);
}

vec3 gradient4(float s) {
  if (s < 0.43) return mix(uBase0, uBase1, s / 0.43);
  if (s < 0.8) return mix(uBase1, uBase2, (s - 0.43) / 0.37);
  return mix(uBase2, uBase3, clamp((s - 0.8) / 0.2, 0.0, 1.0));
}

// Distance (in object units) from q to the nearest stipple point projected on the sphere.
// Checks the 2x2x2 lattice cells closest to q so points are never clipped at cell borders.
float stipple(vec3 q, out vec3 seed) {
  vec3 g = q * DOT_CELLS;
  vec3 base = floor(g - 0.5);
  float best = 1e3;
  seed = vec3(0.0);
  for (int i = 0; i < 8; i++) {
    vec3 cell = base + vec3(float(i & 1), float((i >> 1) & 1), float((i >> 2) & 1));
    vec3 h = hash33(cell);
    vec3 pt = normalize((cell + 0.2 + 0.6 * h) / DOT_CELLS);
    float d = length(pt - q);
    if (d < best) { best = d; seed = pt; }
  }
  return best;
}

void main() {
  vec3 n = normalize(vNormalW);
  float facing = max(dot(n, vViewDir), 0.0);
  vec3 q = normalize(vPosO);
  float t = uTime * 0.6;

  // Softly lit body: radial gradient from a key light at the upper left (view space).
  float s = length(n.xy - vec2(-0.36, 0.36));
  vec3 col = gradient4(s);
  // The body takes the colour of the state and keeps its own light and shade.
  float shadeOfBody = dot(col, vec3(0.299, 0.587, 0.114));
  float shadeOfState = max(dot(uState, vec3(0.299, 0.587, 0.114)), 0.05);
  col = mix(col, uState * shadeOfBody / shadeOfState, uStateMix * 0.72);

  // Private: the body closes, dark and even, and only its edge keeps the light of the state.
  vec3 smoke = uBase2 * (0.34 + 0.3 * facing) + uState * 0.2 * exp(-3.2 * dot(n.xy, n.xy));
  smoke += uState * 0.55 * pow(1.0 - facing, 2.6);
  col = mix(col, smoke, uVeil * 0.94);
  float open = 1.0 - 0.8 * uVeil;

  // Stipple: brightness follows two crossing travelling waves.
  vec3 seed;
  float dd = stipple(q, seed);
  float wave = sin(dot(seed, vec3(12.0, 8.0, 5.0)) + t * 3.0) + 0.65 * cos(seed.z * 18.0 - seed.y * 12.0 + t * 2.0);
  float shade = max(0.0, 0.35 + 0.35 * wave + 0.32 * facing) * (1.0 + 0.5 * uEnergy);
  float px = max(fwidth(dd), 1e-4);
  float radius = (0.0012 + 0.0032 * shade);
  float dotCov = 1.0 - smoothstep(radius - px * 0.5, radius + px * 0.75, dd);
  float hue = (uDotHue + 18.0 * sin(seed.y * 3.0 + t) + 18.0 * cos(seed.x * 3.0)) / 360.0;
  vec3 dotCol = hsl2rgb(vec3(hue, uDotHsl.x, uDotHsl.y + uDotHsl.z * min(shade, 1.0)));
  dotCol = mix(dotCol, uState, uStateMix * 0.6);
  col = mix(col, dotCol, dotCov * clamp(0.15 + 0.62 * shade, 0.0, 1.0) * open);

  // Contour lines: latitudes bent by slow longitudinal waves; energy adds turbulence.
  float lat = asin(clamp(q.y, -1.0, 1.0));
  float lon = atan(q.z, q.x);
  float warp = 0.15 * sin(lon * 3.0 + t * 2.0) + 0.07 * sin(lon * 7.0 - t)
             + uEnergy * 0.12 * bragNoise(q * 2.5 + vec3(0.0, t * 0.8, 0.0));
  float f = (lat - warp) / LAT_SPAN * LINES;
  float idx = floor(f + 0.5);
  if (abs(idx) <= LINES) {
    bool major = mod(idx + LINES, 5.0) < 0.5;
    float dist = abs(f - idx) / max(fwidth(f), 1e-4);  // pixels to the line centre
    float halfW = major ? 0.75 : 0.42;
    float cov = 1.0 - smoothstep(halfW - 0.5, halfW + 0.5, dist);
    vec4 lc = major ? uMajor : uLine;
    vec3 lineCol = mix(lc.rgb, uState, uStateMix * 0.7);
    col = mix(col, lineCol, cov * lc.a * (1.0 + 0.8 * uEnergy) * open);
  }

  // Specular-like sheen and a thin rim.
  float hs = clamp(length(n.xy - vec2(-0.3, 0.33)) / 0.85, 0.0, 1.0);
  col = mix(col, uHigh.rgb, uHigh.a * (1.0 - hs) * (1.0 - 0.45 * uVeil));
  col = mix(col, mix(uBase2, uState * 0.8, uStateMix * 0.6) * 0.62, uGlass * 0.75 * pow(1.0 - facing, 2.4));
  float shine = max(dot(n, normalize(vec3(-0.42, 0.56, 0.72))), 0.0);
  col = mix(col, vec3(1.0), uGlass * (0.62 * pow(shine, 60.0) + 0.2 * pow(shine, 9.0)));
  col += uGlass * 0.22 * mix(uState, vec3(1.0), 0.4) * pow(max(dot(n, normalize(vec3(0.5, -0.66, 0.42))), 0.0), 5.0);
  float rim = 1.0 - smoothstep(0.0, max(fwidth(facing) * 1.6, 0.02), facing);
  col = mix(col, uRim.rgb, rim * uRim.a);

  col += uFlash * (0.16 + 0.34 * (1.0 - facing)) * mix(uState, vec3(1.0), 0.35);

  float gray = dot(col, vec3(0.3333));
  col = mix(col, vec3(gray) * 0.7, uDim);
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;

/** The icon of a private request, in relief inside the sphere (`mark.ts`). */
export const markVertexShader = /* glsl */ `
varying vec3 vNormalV;
varying vec3 vAtV;
void main() {
  vec4 at = modelViewMatrix * vec4(position, 1.0);
  vNormalV = normalize(normalMatrix * normal);
  vAtV = -at.xyz;
  gl_Position = projectionMatrix * at;
}
`;

export const markFragmentShader = /* glsl */ `
uniform vec3 uState;
uniform float uVeil;
varying vec3 vNormalV;
varying vec3 vAtV;
void main() {
  vec3 n = normalize(vNormalV);
  float facing = max(dot(n, normalize(vAtV)), 0.0);
  // The same key light as the body, from the upper left.
  float light = max(dot(n, normalize(vec3(-0.5, 0.7, 0.75))), 0.0);
  vec3 pale = mix(vec3(1.0), uState, 0.22);
  vec3 col = pale * (0.42 + 0.58 * light) + vec3(0.35) * pow(light, 14.0);
  col = mix(col, uState, 0.5 * pow(1.0 - facing, 2.0));
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), smoothstep(0.35, 1.0, uVeil));
}
`;
