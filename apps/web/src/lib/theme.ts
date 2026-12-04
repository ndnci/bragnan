import { createTheme, type MantineColorsTuple } from "@mantine/core";

// Mantine needs a 10-shade palette for its own components; our tokens (globals.css) stay the
// source of truth for surfaces and text. Shades derived from the accent #b9b1ff / #5b4bbd.
const accent: MantineColorsTuple = [
  "#f1efff",
  "#e0dcff",
  "#c9c2ff",
  "#b9b1ff",
  "#a196f5",
  "#8b7de8",
  "#7666d6",
  "#5b4bbd",
  "#4b3da0",
  "#3c3082",
];

export const theme = createTheme({
  primaryColor: "accent",
  colors: { accent },
  fontFamily: "var(--font-sans)",
  defaultRadius: "md",
  cursorType: "pointer",
  components: {
    Modal: {
      defaultProps: { radius: "xl", overlayProps: { backgroundOpacity: 0.55, blur: 8 } },
    },
  },
});
