// The arrows of the keyboard in an answer that has the whole window.

import type { Way } from "@bragnan/client/topic";

/** Somewhere the arrows of the keyboard already do something: a field, a slider, a table that scrolls. */
const TAKES_ARROWS =
  'input, textarea, select, pre, [contenteditable="true"], [role="slider"], [role="tablist"], [role="radiogroup"], [role="menu"], [role="listbox"], [role="grid"], .markdown-table, .run-steps';

/** The way a key asks for in an answer that has the whole window; Shift goes to the end of the topic. */
export function wayOfKey(
  e: Pick<
    KeyboardEvent,
    "key" | "shiftKey" | "ctrlKey" | "metaKey" | "altKey" | "target" | "defaultPrevented"
  >,
  rtl: boolean,
): Way | null {
  if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return null;
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return null;
  // The page itself, pressed with nothing chosen in it, has no `closest`.
  if ((e.target as Partial<Element> | null)?.closest?.(TAKES_ARROWS)) return null;
  const forward = (e.key === "ArrowRight") !== rtl;
  if (e.shiftKey) return forward ? "last" : "first";
  return forward ? "next" : "previous";
}
