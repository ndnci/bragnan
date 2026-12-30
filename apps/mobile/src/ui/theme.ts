import { useMemo } from "react";
import { useColorScheme } from "react-native";
import { accentOn } from "@bragnan/client/accents";
import { chartColors } from "@bragnan/client/chart";
import { useAccent } from "@/accent";

export interface Theme {
  bg: string;
  surface: string;
  text: string;
  muted: string;
  line: string;
  /** The colour the person chose (ADR-0258). */
  accent: string;
  accentText: string;
  danger: string;
  warn: string;
  ok: string;
  /** The colours of the series of a chart, in their order. */
  chart: readonly string[];
}

/** The colours of the web app (apps/web/src/app/globals.css); its lines, made solid. */
const light: Omit<Theme, "accent"> = {
  bg: "#f4f3f9",
  surface: "#ffffff",
  text: "#25223a",
  muted: "#585470",
  line: "#dfdde9",
  accentText: "#ffffff",
  danger: "#b4303c",
  warn: "#8a5920",
  ok: "#1f7a60",
  chart: chartColors.light,
};

const dark: Omit<Theme, "accent"> = {
  bg: "#0b0d13",
  surface: "#141722",
  text: "#f1f0f7",
  muted: "#9194a7",
  line: "#262936",
  accentText: "#0b0d13",
  danger: "#f2a0a7",
  warn: "#e5b97f",
  ok: "#87d5ba",
  chart: chartColors.dark,
};

/** This much of the first colour in the second, both as `#rrggbb`. */
export function mix(color: string, into: string, much: number): string {
  const part = (hex: string, at: number) => parseInt(hex.slice(at, at + 2), 16);
  const one = (at: number) => Math.round(part(color, at) * much + part(into, at) * (1 - much));
  return `#${[1, 3, 5].map((at) => one(at).toString(16).padStart(2, "0")).join("")}`;
}

/** Under words that stand on the sky of the conversation: a sphere passing behind never hides them. */
export function overSky(theme: Theme) {
  return { backgroundColor: `${theme.surface}d6`, borderRadius: 16 };
}

export function useTheme(): Theme {
  const page = useColorScheme() === "dark" ? "dark" : "light";
  const accent = useAccent();
  return useMemo(
    () => ({ ...(page === "dark" ? dark : light), accent: accentOn(accent, page) }),
    [page, accent],
  );
}
