/** What was written in a file and not saved yet, with the version it was written from. */
export interface Draft {
  version: number;
  text: string;
}

const key = (file: string) => `bragnan-file-draft:${file}`;

/**
 * Drafts live in the tab (`sessionStorage`): they survive a reload and going elsewhere in the app,
 * never another tab or another person on this browser, and signing out forgets them all.
 */
export function keptDraft(file: string): Draft | null {
  try {
    const kept = JSON.parse(sessionStorage.getItem(key(file)) ?? "null") as Partial<Draft> | null;
    return typeof kept?.version === "number" && typeof kept.text === "string"
      ? { version: kept.version, text: kept.text }
      : null;
  } catch {
    return null;
  }
}

export function keepDraft(file: string, draft: Draft): void {
  try {
    sessionStorage.setItem(key(file), JSON.stringify(draft));
  } catch {
    // No room left, or storage is off: the text is still on the screen.
  }
}

export function forgetDraft(file: string): void {
  try {
    sessionStorage.removeItem(key(file));
  } catch {
    // Storage is off: there is nothing to forget.
  }
}

const MESSAGE = "bragnan-message-draft";

/** What was being written in the message box when the page went away. */
export function keptMessage(): string {
  try {
    return sessionStorage.getItem(MESSAGE) ?? "";
  } catch {
    return "";
  }
}

export function keepMessage(text: string): void {
  try {
    if (text) sessionStorage.setItem(MESSAGE, text);
    else sessionStorage.removeItem(MESSAGE);
  } catch {
    // No room left, or storage is off: the text is still on the screen.
  }
}

export function forgetDrafts(): void {
  keepMessage("");
  try {
    for (const name of Object.keys(sessionStorage))
      if (name.startsWith(key(""))) sessionStorage.removeItem(name);
  } catch {
    // Storage is off: there is nothing to forget.
  }
}
