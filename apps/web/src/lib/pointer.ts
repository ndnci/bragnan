// Our pointer, as the server writes it into the page (app/layout.tsx): no React here, so a server
// component can use it. The choice itself is kept by lib/pointerLight.ts.

/** Where this device keeps its choice: "system" for the system's pointer. */
export const POINTER_KEY = "bragnan.pointer";

const CURSORS = { arrow: { x: 5, y: 3, fallback: "default" }, hand: { x: 11, y: 4, fallback: "pointer" } };

/**
 * Our pointer's images, under the path the app is served from: the demo lives under `/demo`, and a
 * CSS `url("/cursors/…")` would look for them at the site's root. The layout puts them on `<html>`
 * from the server, so the first paint already has them: set later, the browser would show its own
 * pointer until then. PNG rather than SVG: a browser draws an SVG pointer again on every change, and
 * shows its own in between (the PNGs are drawn from the SVGs beside them, their sources). `-hd`
 * adds the sharper image for high-density screens (globals.css uses it where `image-set()` is
 * understood).
 */
export function cursorImages(base: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [name, c] of Object.entries(CURSORS)) {
    const one = `"${base}/cursors/${name}.png"`;
    const two = `"${base}/cursors/${name}@2x.png"`;
    out[`--cursor-${name}`] = `url(${one}) ${c.x} ${c.y}, ${c.fallback}`;
    out[`--cursor-${name}-hd`] = `image-set(url(${one}) 1x, url(${two}) 2x) ${c.x} ${c.y}, ${c.fallback}`;
  }
  return out;
}

/** The images to fetch with the page, one per pointer at this screen's density, so the first hover never waits. */
export function cursorPreloads(base: string): { href: string; srcSet: string }[] {
  return Object.keys(CURSORS).map((n) => ({
    href: `${base}/cursors/${n}.png`,
    srcSet: `${base}/cursors/${n}.png 1x, ${base}/cursors/${n}@2x.png 2x`,
  }));
}

/**
 * Runs before the first paint: our pointer unless this device asked for the system one. The
 * attribute is what globals.css looks at; `setPointerLight` changes it afterwards.
 */
export const pointerScript = `try{document.documentElement.dataset.pointer=localStorage.getItem(${JSON.stringify(
  POINTER_KEY,
)})==="system"?"system":"light"}catch(e){document.documentElement.dataset.pointer="light"}`;
