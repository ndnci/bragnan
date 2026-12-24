/** `styles` of a button whose words may be long: they go to the next line, where Mantine cuts them. */
export const longLabel = {
  root: { height: "auto", minHeight: "var(--button-height)", paddingBlock: 3 },
  label: {
    whiteSpace: "normal",
    textAlign: "start",
    overflowWrap: "anywhere",
    height: "auto",
    lineHeight: 1.35,
  },
} as const;
