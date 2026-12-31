/**
 * What is typed on the keyboard an Android phone shows, for a terminal, as soon as it is typed. That keyboard writes a
 * word in the text field and changes it until it is over; xterm.js waits for that end, so that a "c" after Ctrl or a "y"
 * without Enter never left. Used by the web (`TerminalView.tsx`) and by the page of the phone app, for which
 * `scripts/phone-terminal.mjs` makes a script of this file: it imports nothing.
 */

/** Kept in the field, so that the keyboard has something to delete when what is deleted was not typed there. */
const FILL = "  ";
/** The key that a keyboard gives for whatever it writes by itself. */
const WRITES = 229;

/** What a terminal has to be sent for the field to go from one text to the other: deletions, then what is new. */
export function change(before: string, after: string): string {
  const [was, is] = [Array.from(before), Array.from(after)];
  let same = 0;
  while (same < was.length && same < is.length && was[same] === is[same]) same++;
  const typed = is.slice(same).join("");
  // A key of Enter is a carriage return for a terminal; the field holds a new line.
  return "\x7f".repeat(was.length - same) + typed.replace(/\r?\n/g, "\r");
}

export const isAndroid = (agent: string) => /android/i.test(agent);

/** Gives `typed` what the keyboard writes in the field of a terminal, before xterm.js sees it. Returns how to stop. */
export function softKeyboard(field: HTMLTextAreaElement, typed: (text: string) => void): () => void {
  const around = field.parentElement;
  if (!around) return () => {};
  let before: string | null = null;
  /** A key of a real keyboard is down: xterm.js sends it, and the field gets it too. */
  let real = false;
  const fill = () => {
    field.value = FILL;
    field.setSelectionRange(FILL.length, FILL.length);
  };
  const on: Record<string, (e: Event) => void> = {
    keydown: (e) => {
      real = (e as KeyboardEvent).keyCode !== WRITES;
      if (!real) e.stopPropagation();
    },
    keyup: () => {
      real = false;
      // xterm.js empties the field after some of them.
      if (field.value.length < FILL.length) fill();
    },
    compositionstart: (e) => e.stopPropagation(),
    compositionupdate: (e) => e.stopPropagation(),
    compositionend: (e) => e.stopPropagation(),
    beforeinput: () => {
      before = field.value;
    },
    input: (e) => {
      if (real) return;
      e.stopPropagation();
      const text = change(before ?? FILL, field.value);
      before = null;
      if (text) typed(text);
      // A line is over, or nothing is left to delete.
      if (field.value.includes("\n") || field.value.length < FILL.length) fill();
    },
    focusin: fill,
  };
  // On the way down to the field, where xterm.js listens.
  for (const [name, listen] of Object.entries(on)) around.addEventListener(name, listen, true);
  return () => {
    for (const [name, listen] of Object.entries(on)) around.removeEventListener(name, listen, true);
  };
}
