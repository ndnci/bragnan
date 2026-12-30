/** Turns the violet of the sphere, and of what is around it, into the colour a person chose (ADR-0258). */

/** A hue of OKLCH in degrees, and how vivid the colour is next to the violet: `contracts/accents.json`. */
export interface Tint {
  hue: number;
  chroma: number;
}

type Rgb = [number, number, number];

const plain = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const coded = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);

const luminance = ([r, g, b]: Rgb) => 0.2126 * plain(r) + 0.7152 * plain(g) + 0.0722 * plain(b);

/** How vivid a colour is, in OKLab (Björn Ottosson, public domain). */
function vividness([red, green, blue]: Rgb): number {
  const [r, g, b] = [plain(red), plain(green), plain(blue)];
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return Math.hypot(
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  );
}

/** The colour of this lightness, as vivid as a screen can show it, up to `chroma`. */
function shown(lightness: number, chroma: number, hue: number): Rgb {
  const angle = (hue * Math.PI) / 180;
  for (let c = chroma; ; c = Math.max(0, c - 0.004)) {
    const [a, b] = [c * Math.cos(angle), c * Math.sin(angle)];
    const l = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3;
    const m = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3;
    const s = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3;
    const rgb: Rgb = [
      4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
      -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
      -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ];
    if (c === 0 || rgb.every((x) => x > -0.0001 && x < 1.0001))
      return rgb.map((x) => coded(Math.min(1, Math.max(0, x)))) as Rgb;
  }
}

/** `color` in the hue of the tint, as light as it was: what stands on it stays as easy to read. */
export function tinted(color: Rgb, tint: Tint | null): Rgb {
  if (!tint) return color;
  const [want, chroma] = [luminance(color), vividness(color) * tint.chroma];
  let [low, high] = [0, 1];
  for (let i = 0; i < 16; i++) {
    const middle = (low + high) / 2;
    if (luminance(shown(middle, chroma, tint.hue)) < want) low = middle;
    else high = middle;
  }
  return shown((low + high) / 2, chroma, tint.hue);
}

const read = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255) as Rgb;
const written = (rgb: Rgb) =>
  `#${rgb
    .map((x) =>
      Math.round(x * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;

/** The same for a colour written `#rrggbb`. */
export const tintedHex = (hex: string, tint: Tint | null) => (tint ? written(tinted(read(hex), tint)) : hex);

/** The same for `rgba(r,g,b,a)`. */
export function tintedRgba(css: string, tint: Tint | null): string {
  if (!tint) return css;
  const [r = 0, g = 0, b = 0, a = 1] = css.match(/[\d.]+/g)!.map(Number);
  const [red, green, blue] = tinted([r / 255, g / 255, b / 255], tint).map((x) => Math.round(x * 255));
  return `rgba(${red},${green},${blue},${a})`;
}

/** The hue of a colour in degrees, as `hsl()` counts it. */
function hslHue([r, g, b]: Rgb): number {
  const [max, min] = [Math.max(r, g, b), Math.min(r, g, b)];
  const d = max - min;
  if (d === 0) return 0;
  const sixth = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return sixth * 60;
}

const VIOLET = read("#9d8cff");

/** How far the planets turn with the sphere, in degrees of `hsl()`: each kind keeps its distance from the others. */
export const turnOf = (tint: Tint | null) =>
  tint ? (hslHue(tinted(VIOLET, tint)) - hslHue(VIOLET) + 360) % 360 : 0;
