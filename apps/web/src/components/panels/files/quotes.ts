import { findQuote, quoted } from "@bragnan/client/notes";

/** The pieces of text of an element, in the order they are read. */
function pieces(root: Node): Text[] {
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const out: Text[] = [];
  while (walk.nextNode()) out.push(walk.currentNode as Text);
  return out;
}

/** What is selected in an element, and where it is on the screen; null when nothing is, or something else. */
export function selectedIn(root: HTMLElement | null): { words: string; box: DOMRect } | null {
  const selection = window.getSelection();
  if (!root || !selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return null;
  const words = quoted(selection.toString());
  return words ? { words, box: range.getBoundingClientRect() } : null;
}

/** Selects the quoted words where they are, and brings them on the screen. False when they are not there any more. */
export function showQuote(root: HTMLElement | null, quote: string): boolean {
  if (!root) return false;
  const texts = pieces(root);
  const found = findQuote(
    texts.map((t) => t.data),
    quote,
  );
  if (!found) return false;
  const range = document.createRange();
  range.setStart(texts[found.from[0]]!, found.from[1]);
  range.setEnd(texts[found.to[0]]!, found.to[1]);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  range.startContainer.parentElement?.scrollIntoView({ block: "center" });
  return true;
}
