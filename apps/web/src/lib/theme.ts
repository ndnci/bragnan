import { createTheme, SegmentedControl, type MantineColorsTuple } from "@mantine/core";
import type { Accent } from "@bragnan/client/accents";

// Mantine draws inputs, tracks and menus of the dark theme from this scale: its neutral greys are
// replaced by steps between our own surfaces, so nothing looks borrowed from another interface.
const dark: MantineColorsTuple = [
  "#d3d3e0",
  "#b6b8c9",
  "#9194a7",
  "#6c6f85",
  "#2c3042",
  "#242838",
  "#1b1e2b",
  "#141722",
  "#0f1119",
  "#0b0d13",
];

/** Mantine's own heights of a field or a button, by size (pixels). */
const FIELD_HEIGHT: Record<string, number> = { xs: 30, sm: 36, md: 42, lg: 50, xl: 60 };

/**
 * An open window holds the page behind it still. By itself it also refuses two fingers, so that a page already
 * zoomed in on a phone stays zoomed in until the window closes, with parts of it out of reach.
 */
const removeScrollProps = { allowPinchZoom: true };

/**
 * Mantine's theme in the colour the person chose: its components take ten shades of it (contracts/accents.json). Our
 * tokens (globals.css) stay the source of truth for surfaces and text.
 */
export const themeOf = (accent: Accent) => ({
  ...theme,
  colors: { ...theme.colors, accent: accent.shades as unknown as MantineColorsTuple },
});

const theme = createTheme({
  primaryColor: "accent",
  colors: { dark },
  fontFamily: "var(--font-sans)",
  defaultRadius: "md",
  cursorType: "pointer",
  components: {
    // As tall as the fields and buttons of its size, beside which it stands.
    SegmentedControl: SegmentedControl.extend({
      styles: (_theme, { size }) => ({
        // Where a language is too long for the line, the choices go on below instead of being cut.
        root: { padding: 2, maxWidth: "100%", flexWrap: "wrap" },
        label: {
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          minHeight: (FIELD_HEIGHT[size ?? "sm"] ?? 36) - 4,
        },
        // An icon and its word stand in the middle, not on a line of text with room for a "g" below.
        innerLabel: { display: "flex", alignItems: "center", justifyContent: "center" },
      }),
    }),
    // Under these names, every window and drawer takes it, those made of their parts too (LargeWindow).
    ModalRoot: { defaultProps: { removeScrollProps } },
    DrawerRoot: { defaultProps: { removeScrollProps } },
    Modal: {
      defaultProps: {
        radius: "xl",
        overlayProps: { color: "var(--veil)", backgroundOpacity: 0.55, blur: 8 },
      },
    },
  },
});
