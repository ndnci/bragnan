import { useColorScheme } from "react-native";
import { chartColors } from "@bragnan/client/chart";

export interface Theme {
  bg: string;
  surface: string;
  text: string;
  muted: string;
  line: string;
  accent: string;
  accentText: string;
  danger: string;
  warn: string;
  ok: string;
  /** The colours of the series of a chart, in their order. */
  chart: readonly string[];
}

/** The colours of the web app (apps/web/src/app/globals.css); its lines, made solid. */
const light: Theme = {
  bg: "#f4f3f9",
  surface: "#ffffff",
  text: "#25223a",
  muted: "#6b6880",
  line: "#dfdde9",
  accent: "#5b4bbd",
  accentText: "#ffffff",
  danger: "#b4303c",
  warn: "#8a5920",
  ok: "#1f7a60",
  chart: chartColors.light,
};

const dark: Theme = {
  bg: "#0b0d13",
  surface: "#141722",
  text: "#f1f0f7",
  muted: "#9194a7",
  line: "#262936",
  accent: "#b9b1ff",
  accentText: "#0b0d13",
  danger: "#f2a0a7",
  warn: "#e5b97f",
  ok: "#87d5ba",
  chart: chartColors.dark,
};

export function useTheme(): Theme {
  return useColorScheme() === "dark" ? dark : light;
}
