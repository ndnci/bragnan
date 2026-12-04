"use client";

import dynamic from "next/dynamic";
import { useSyncExternalStore } from "react";
import { useReducedMotion } from "@mantine/hooks";
import type { PresenceState } from "@/lib/store";
import { sphereTargets, type SphereTheme } from "./states";

const SphereCanvas = dynamic(() => import("./SphereCanvas"), {
  ssr: false,
  loading: () => <SphereFallback />,
});

let webgl2: boolean | undefined;
function supportsWebGL2(): boolean {
  if (webgl2 === undefined) {
    try {
      webgl2 = Boolean(document.createElement("canvas").getContext("webgl2"));
    } catch {
      webgl2 = false;
    }
  }
  return webgl2;
}
const noopSubscribe = () => () => {};

export function Sphere({ state, theme }: { state: PresenceState; theme: SphereTheme }) {
  const reducedMotion = useReducedMotion() ?? false;
  const webgl = useSyncExternalStore<boolean | null>(noopSubscribe, supportsWebGL2, () => null);
  if (webgl === false) return <SphereFallback state={state} />;
  if (webgl === null) return <SphereFallback />;
  return <SphereCanvas state={state} theme={theme} reducedMotion={reducedMotion} />;
}

const ringColor: Record<string, string> = {
  accent: "var(--accent)",
  teal: "var(--ok)",
  amber: "var(--warn)",
  red: "var(--danger)",
  green: "var(--ok)",
};

/** Non-WebGL rendition: a layered gradient orb that still reflects the state color. */
export function SphereFallback({ state = "idle" }: { state?: PresenceState }) {
  const t = sphereTargets[state];
  return (
    <div
      aria-hidden="true"
      className="absolute inset-0 rounded-full"
      style={{
        background: `radial-gradient(circle at 32% 30%, color-mix(in srgb, var(--accent) 55%, white) 0%, color-mix(in srgb, var(--accent) 40%, var(--bg)) 38%, color-mix(in srgb, var(--accent) 12%, var(--bg)) 78%)`,
        boxShadow: `inset 0 0 60px color-mix(in srgb, ${ringColor[t.state]} ${Math.round(30 + t.stateMix * 50)}%, transparent), 0 0 0 1px color-mix(in srgb, var(--accent) 35%, transparent)`,
        filter: t.dim > 0 ? "grayscale(0.8) brightness(0.8)" : undefined,
      }}
    />
  );
}
