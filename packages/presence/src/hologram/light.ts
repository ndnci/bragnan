/**
 * The light of the hologram: a cone that leaves the top of the sphere, and the picture it carries.
 * Colours are given already multiplied by their strength.
 */

const noise = /* glsl */ `
float hash(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
`;

export const paneVertex = /* glsl */ `
varying vec2 vUv;
void main() {
  vUv = uv;
  vec3 p = position;
  // A sheet of light, bent a little around the one who looks.
  p.z += 0.16 * (p.x * p.x - 0.4);
  gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
}
`;

export const paneFragment = /* glsl */ `
varying vec2 vUv;
uniform sampler2D uPicture;
uniform float uClock;
uniform float uForm;
uniform float uPale;
uniform float uLight;
uniform vec3 uState;
${noise}
vec4 at(vec2 p) {
  vec2 inside = step(vec2(0.0), p) * step(p, vec2(1.0));
  return texture2D(uPicture, p) * inside.x * inside.y;
}
void main() {
  // It gathers grain by grain, from the side of the sphere up.
  vec2 cell = floor(vUv * vec2(64.0, 40.0));
  float n = hash(cell);
  float order = (vUv.y * 0.55 + n * 0.45) * 0.86;
  float here = smoothstep(order, order + 0.14, uForm);
  float front = here * (1.0 - here) * 4.0;
  vec2 p = vUv;
  p.x += (n - 0.5) * 0.10 * (1.0 - here);
  p.y -= 0.12 * (1.0 - here);

  // Now and then a line slips sideways.
  float beat = floor(uClock * 7.0);
  float slip = step(0.965, hash(vec2(beat, 3.0))) * step(0.90, hash(vec2(floor(vUv.y * 26.0), beat)));
  p.x += slip * 0.012;

  float split = 0.0013 + slip * 0.004;
  vec4 c = at(p);
  c.r = mix(c.r, at(p + vec2(split, 0.0)).r, 0.8);
  c.b = mix(c.b, at(p - vec2(split, 0.0)).b, 0.8);

  // Light spills around what is drawn.
  vec4 spill = texture2D(uPicture, clamp(p, 0.0, 1.0), 4.0);
  float dark = 1.0 - uLight;
  c.rgb += spill.rgb * 0.5 * dark;
  c.a = max(c.a, spill.a * mix(0.22, 0.10, uLight));

  // Lines of the projection, and a band that climbs.
  float line = 0.90 + 0.10 * sin(vUv.y * 440.0);
  float climb = fract(uClock * 0.13) * 1.5 - 0.25;
  float band = exp(-pow((vUv.y - climb) * 11.0, 2.0));
  vec2 edge = smoothstep(vec2(0.0), vec2(0.16, 0.22), vUv) * smoothstep(vec2(0.0), vec2(0.16, 0.22), 1.0 - vUv);
  float veil = edge.x * edge.y * (0.05 + 0.05 * band);
  c.rgb += uState * veil + c.rgb * band * 0.28 * dark;
  c.a = max(c.a, veil * mix(0.6, 1.0, uLight));

  float breath = 0.965 + 0.035 * sin(uClock * 2.3) * sin(uClock * 5.1);
  // Pale while it waits, less so by day, where it is ink.
  c *= line * breath * here * mix(uPale, sqrt(uPale), uLight);
  // The grains that settle shine.
  float grain = front * edge.x * edge.y * (0.20 + 0.45 * n);
  c.rgb += uState * grain;
  c.a = max(c.a, grain * mix(0.5, 1.0, uLight));
  gl_FragColor = clamp(c, 0.0, 1.0);
}
`;

export const beamVertex = /* glsl */ `
varying vec2 vUv;
void main() {
  vUv = uv;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`;

export const beamFragment = /* glsl */ `
varying vec2 vUv;
uniform float uClock;
uniform float uBeam;
uniform float uPale;
uniform float uLight;
uniform vec3 uState;
${noise}
void main() {
  float up = vUv.y;
  float half_ = mix(0.05, 0.96, pow(up, 0.85));
  float x = (vUv.x * 2.0 - 1.0) / half_;
  float inside = smoothstep(1.0, 0.72, abs(x));
  // Rays that turn slowly around its axis.
  float rays = 0.72 + 0.16 * sin(x * 9.0 + uClock * 0.7) + 0.12 * sin(x * 23.0 - uClock * 1.1);
  // On a light page a glow hardly shows: stronger there, and as far as what it carries.
  float fade = pow(1.0 - up, mix(1.35, 0.75, uLight)) * smoothstep(0.0, 0.05, up);
  float glow = inside * rays * fade * mix(0.55, 0.78, uLight);
  // Specks of light carried up.
  float specks = 0.0;
  for (int i = 0; i < 14; i++) {
    float k = float(i);
    float life = fract(uClock * (0.10 + 0.10 * hash(vec2(k, 1.0))) + hash(vec2(k, 2.0)));
    float lane = (hash(vec2(k, 3.0)) * 2.0 - 1.0) * 0.8 + 0.06 * sin(uClock + k);
    vec2 d = vec2((vUv.x * 2.0 - 1.0) - lane * mix(0.05, 0.96, pow(life, 0.85)), (up - life) * 0.9);
    specks += smoothstep(0.022, 0.0, length(d)) * sin(life * 3.14159);
  }
  float a = (glow + specks * 0.7) * uPale * smoothstep(0.0, 1.0, uBeam * 1.6 - up * 0.6);
  vec3 tint = mix(mix(uState, vec3(1.0), 0.30), uState * 0.85, uLight);
  gl_FragColor = vec4(tint * a, a * mix(0.55, 0.75, uLight));
}
`;
