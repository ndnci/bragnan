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

/** How many files answer a page at once, and what one browser holds of them (ADR-0242). */
export const MAX_FILES_AT_ONCE = 20;
const MAX_FILES_BYTES = 1024 * 1024 * 1024;

/** The longest text sent at once; a longer one goes in several times. */
const MAX_TEXT = 20_000;

/** Why these files cannot answer the page, or null when they can. */
export function notGiven(
  files: { size: number }[],
  multiple: boolean,
): "one" | "tooMany" | "limits" | "empty" | null {
  if (!multiple && files.length > 1) return "one";
  if (files.length > MAX_FILES_AT_ONCE) return "tooMany";
  // A folder that was dropped is a file without a size.
  if (files.some((f) => f.size === 0)) return "empty";
  return files.reduce((sum, f) => sum + f.size, 0) > MAX_FILES_BYTES ? "limits" : null;
}

/** A pasted text as the page takes it: in pieces, none of which cuts a character in two. */
export function piecesOf(text: string, longest = MAX_TEXT): string[] {
  const pieces: string[] = [];
  let piece = "";
  for (const c of text) {
    if (piece.length + c.length > longest) {
      pieces.push(piece);
      piece = "";
    }
    piece += c;
  }
  return piece ? [...pieces, piece] : pieces;
}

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
  // What is pasted is on this device: the browser gives it to the live view, which sends it (`onPaste`).
  if (e.key.toLowerCase() === "v" && (e.ctrlKey || e.metaKey) && !e.altKey) return null;
  if (/^[A-Za-z0-9]$/.test(e.key) && mods.length > 0) return { key: [...mods, e.key].join("+") };
  return null;
}
