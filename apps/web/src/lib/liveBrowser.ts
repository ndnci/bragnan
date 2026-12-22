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
