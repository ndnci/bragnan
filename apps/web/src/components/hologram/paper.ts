import { HEIGHT, WIDTH } from "@bragnan/presence/pen";
import { Projection } from "@bragnan/presence/projection";

/** The projection of the page, which draws on a canvas nobody sees. */
export function makeProjection(): Projection {
  const canvas = typeof document === "undefined" ? null : document.createElement("canvas");
  if (canvas) [canvas.width, canvas.height] = [WIDTH, HEIGHT];
  return new Projection(canvas?.getContext("2d") ?? null);
}

/** That canvas, for the light that carries it (universe/UniverseCanvas.tsx). */
export const paperOf = (p: Projection) => (p.paper as CanvasRenderingContext2D | null)?.canvas ?? null;
