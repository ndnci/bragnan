import { Platform } from "react-native";

/** The phone's own font for code. */
export const MONO = Platform.select({ ios: "Menlo", default: "monospace" });
