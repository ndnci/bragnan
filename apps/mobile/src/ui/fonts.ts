import { Platform, type TextStyle } from "react-native";

/** The phone's own font for code. */
export const MONO = Platform.select({ ios: "Menlo", default: "monospace" });

/** Inter, made by scripts/inter-font.py: the letters it does not have come from the phone's own fonts. */
export const INTER = {
  "Inter-Regular": require("../../assets/fonts/Inter-Regular.ttf"),
  "Inter-Medium": require("../../assets/fonts/Inter-Medium.ttf"),
  "Inter-SemiBold": require("../../assets/fonts/Inter-SemiBold.ttf"),
  "Inter-Bold": require("../../assets/fonts/Inter-Bold.ttf"),
};

/** The file of a weight. */
export function interOf(weight: TextStyle["fontWeight"]): keyof typeof INTER {
  if (weight === "bold") return "Inter-Bold";
  const heavy = Number(weight ?? 400);
  if (heavy >= 700) return "Inter-Bold";
  if (heavy >= 600) return "Inter-SemiBold";
  return heavy >= 500 ? "Inter-Medium" : "Inter-Regular";
}
