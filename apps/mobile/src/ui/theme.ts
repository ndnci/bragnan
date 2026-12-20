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

const light: Theme = {
  bg: "#f7f6f3",
  surface: "#ffffff",
  text: "#1c1b19",
  muted: "#6b6862",
  line: "#e4e1db",
  accent: "#4b3fc4",
  accentText: "#ffffff",
  danger: "#b3261e",
  warn: "#8a5a00",
  ok: "#3f7d58",
  chart: chartColors.light,
};

const dark: Theme = {
  bg: "#14121f",
  surface: "#1f1c2e",
  text: "#ecebe7",
  muted: "#a29f98",
  line: "#34314a",
  accent: "#b9b1ff",
  accentText: "#14121f",
  danger: "#ffb4ab",
  warn: "#f0c36b",
  ok: "#6fbf8b",
  chart: chartColors.dark,
};

export function useTheme(): Theme {
  return useColorScheme() === "dark" ? dark : light;
}
