"use client";

import { useElementSize } from "@mantine/hooks";
import { useEffect, useRef } from "react";
import { fit, type Planet, type Thread } from "@bragnan/presence/universe";
import type { SphereTheme } from "@bragnan/presence/states";
import { tintedHex, turnOf, type Tint } from "@bragnan/presence/tint";

/** Without WebGL: the same planets at the same places, drawn once, flat. */
export function UniverseStill({
  planets,
  threads,
  theme,
  tint,
}: {
  planets: Planet[];
  threads: Thread[];
  theme: SphereTheme;
  tint: Tint | null;
}) {
  const { ref: host, width, height } = useElementSize();
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (!ctx || !width || !height) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    ctx.canvas.width = width * ratio;
    ctx.canvas.height = height * ratio;
    ctx.scale(ratio, ratio);
    const at = (p: Planet): [number, number] => [((p.u + 1) / 2) * width, ((1 - p.v) / 2) * height];
    const byId = new Map(planets.map((p) => [p.id, p]));
    ctx.lineWidth = 0.6;
    ctx.strokeStyle = tintedHex(theme === "dark" ? "#a99cf4" : "#6655c5", tint);
    for (const t of threads) {
      const to = byId.get(t.to)!;
      ctx.globalAlpha = 0.14 * t.strength * (1 - 0.6 * to.depth);
      ctx.beginPath();
      ctx.moveTo(...(t.from ? at(byId.get(t.from)!) : ([width / 2, height * 0.45] as const)));
      ctx.lineTo(...at(to));
      ctx.stroke();
    }
    const turn = turnOf(tint);
    for (const p of planets) {
      const hue = (p.hue + turn) % 360;
      const [x, y] = at(p);
      const r = (p.size * fit(width / height) * (1 - 0.58 * p.depth) * height) / 2;
      const [plain, light] = theme === "dark" ? [40, 62] : [55, 64];
      const ball = ctx.createRadialGradient(x - r * 0.35, y - r * 0.35, r * 0.1, x, y, r);
      ball.addColorStop(0, `hsl(${hue} 60% ${light + 12}%)`);
      ball.addColorStop(1, `hsl(${hue} ${plain}% ${light - 24}%)`);
      ctx.globalAlpha = (theme === "dark" ? 0.75 : 0.9) - 0.5 * p.depth;
      ctx.fillStyle = ball;
      ctx.beginPath();
      ctx.arc(x, y, r, 0, Math.PI * 2);
      ctx.fill();
    }
  }, [planets, threads, theme, tint, width, height]);
  return (
    <div ref={host} className="absolute inset-0">
      <canvas ref={canvas} className="h-full w-full" data-testid="universe" data-planets={planets.length} />
    </div>
  );
}
