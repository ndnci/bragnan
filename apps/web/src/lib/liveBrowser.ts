// Helpers of the live view of a run's browser (BR-002).

/** Keys the page gets by name (others are typed as text). */
const NAMED = new Set([
  "Enter",
  "Tab",
  "Escape",
  "Backspace",
  "Delete",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
]);

/** The key the page should get for a keyboard event, `{text}` for a printable character, or null. */
/** The reason the assistant gave when it handed the browser over, from the approval's summary. */
export function handoverReason(summary: string): string {
  const json = summary.slice(summary.indexOf(": ") + 2);
  try {
    const v = JSON.parse(json) as { reason?: unknown };
    if (typeof v.reason === "string") return v.reason;
  } catch {
    // Not the expected shape: show it as is.
  }
  return summary;
}

export function keyFor(e: {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): { key: string } | { text: string } | null {
  const mods = [e.ctrlKey && "Control", e.altKey && "Alt", e.metaKey && "Meta"].filter(Boolean) as string[];
  if (NAMED.has(e.key) || /^F([1-9]|1[0-2])$/.test(e.key)) {
    return { key: [...mods, ...(e.shiftKey ? ["Shift"] : []), e.key].join("+") };
  }
  if (e.key.length === 1 && e.key !== " " && mods.length === 0) return { text: e.key };
  if (e.key === " " && mods.length === 0) return { key: "Space" };
  if (/^[A-Za-z0-9]$/.test(e.key) && mods.length > 0) return { key: [...mods, e.key].join("+") };
  return null;
}
