/**
 * What a message being written carries besides its text: files picked, dropped or pasted, and long
 * pasted texts kept aside as text files. Pure functions, so they can be tested without a browser;
 * the phone uses them too, with its own files.
 */

/** What is read of a file: a browser's `File` has it, and so has what a phone picked. */
export interface FileLike {
  name: string;
  type: string;
  size: number;
  lastModified: number;
}

/** Files one message takes (`MAX_ATTACHMENTS` in crates/agent/src/runs.rs). */
export const MAX_ATTACHMENTS = 10;
/** Characters one message takes (`MAX_INPUT_CHARS` in crates/agent/src/runs.rs). */
export const MAX_CHARACTERS = 32_000;
/** A pasted text longer than this becomes an attachment. */
export const LONG_PASTE = 4_000;

export interface DraftItem<F extends FileLike = File> {
  /** Unique in the draft, whatever the file is called. */
  key: number;
  /** What people see, and how the message refers to a pasted text. */
  label: string;
  file: F;
  /** It had no name of its own: a pasted text, or a picture from the clipboard. */
  pasted: boolean;
  /** The contents of a pasted text, to put them back in the message. */
  text?: string;
  /** Its id in Files: it was sent with the message that is being changed, and is not sent twice. */
  sent?: string;
}

/** A file of a message already sent. */
export interface SentFile {
  id: string;
  name: string;
  mime: string;
  size: number;
}

export interface Draft<F extends FileLike = File> {
  items: DraftItem<F>[];
  /** Counters: a number is never given twice in a draft, even after removing an item. */
  keys: number;
  texts: number;
  images: number;
}

export const emptyDraft: Draft<never> = { items: [], keys: 0, texts: 0, images: 0 };

/** Length as the server counts it: characters, not UTF-16 units (an emoji is one). */
export function characters(text: string): number {
  let n = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (c >= 0xd800 && c < 0xdc00 && i + 1 < text.length) i++;
    n++;
  }
  return n;
}

export type Paste = { kind: "files"; files: File[] } | { kind: "text"; text: string } | null;

/**
 * What a paste becomes, or null to let the browser insert it. Office programs put a picture of the
 * copied cells or words next to the text itself: the text is what the person meant.
 */
export function pasteOf(clip: { files: File[]; text: string; html: boolean }): Paste {
  const officeText = clip.html && clip.text.trim() !== "" && clip.files.every((f) => isImage(f));
  if (clip.files.length > 0 && !officeText) return { kind: "files", files: clip.files };
  const text = clip.text.replace(/\r\n?/g, "\n");
  return characters(text) > LONG_PASTE ? { kind: "text", text } : null;
}

/**
 * The long text that came at once between two states of a field, which is how a phone sees a paste, and
 * what is left without it; null when nothing that long came.
 */
export function pastedBetween(before: string, after: string): { text: string; rest: string } | null {
  if (after.length - before.length <= LONG_PASTE) return null;
  let start = 0;
  while (start < before.length && before[start] === after[start]) start++;
  let end = 0;
  while (end < before.length - start && before.at(-1 - end) === after.at(-1 - end)) end++;
  const text = after.slice(start, after.length - end);
  if (characters(text) <= LONG_PASTE) return null;
  return { text, rest: after.slice(0, start) + after.slice(after.length - end) };
}

const isImage = (f: FileLike) => f.type.startsWith("image/");
/** The name browsers give to a picture that has none. */
const isUnnamed = (f: FileLike) => isImage(f) && /^(image|unknown|blob)?(\.\w+)?$/i.test(f.name);

/**
 * Adds files. The very same file added twice is kept once; pictures from the clipboard are all
 * called `image.png`, so each gets its own number and none is taken for another.
 */
export function addFiles<F extends FileLike>(
  draft: Draft<F>,
  files: readonly F[],
  /** Names a pasted picture; null for files picked or dropped, which keep their own names. */
  imageLabel: ((n: number) => string) | null,
): Draft<F> {
  const next = { ...draft, items: [...draft.items] };
  for (const file of files) {
    const unnamed = imageLabel !== null && isUnnamed(file);
    if (
      !unnamed &&
      next.items.some(
        ({ file: f }) => f.name === file.name && f.size === file.size && f.lastModified === file.lastModified,
      )
    )
      continue;
    next.items.push({
      key: next.keys++,
      label: unnamed ? imageLabel(++next.images) : file.name,
      file,
      pasted: unnamed,
    });
  }
  return next;
}

/** Those of a message already sent that can be sent again: what is in the trash or deleted cannot. */
export const stillThere = <F extends SentFile & { deleted_at?: string | null }>(
  files: readonly F[] | null | undefined,
): F[] => (files ?? []).filter((f) => !f.deleted_at);

/** The files of a message that is being changed: they are in Files, only what they are is known here. */
export function sentDraft<F extends FileLike>(
  files: readonly SentFile[],
  make: (file: SentFile) => F,
): Draft<F> {
  const items = files.map((f, key) => ({ key, label: f.name, file: make(f), pasted: false, sent: f.id }));
  return { items, keys: items.length, texts: 0, images: 0 };
}

/** Whether these are the files of the message as it was sent, no more and no less. */
export const sameFiles = (items: readonly DraftItem<FileLike>[], files: readonly SentFile[]): boolean =>
  items.length === files.length && items.every((item, i) => item.sent === files[i]?.id);

/** Keeps a long pasted text aside, as a text file. */
export function addText<F extends FileLike>(
  draft: Draft<F>,
  text: string,
  label: (n: number) => string,
  /** Makes the text file. */
  make: (name: string, text: string) => F,
): Draft<F> {
  const name = label(draft.texts + 1);
  const file = make(`${name}.txt`, text);
  return {
    ...draft,
    keys: draft.keys + 1,
    texts: draft.texts + 1,
    items: [...draft.items, { key: draft.keys, label: name, file, pasted: true, text }],
  };
}

export function removeItem<F extends FileLike>(draft: Draft<F>, key: number): Draft<F> {
  return { ...draft, items: draft.items.filter((i) => i.key !== key) };
}

const two = (n: number) => String(n).padStart(2, "0");

/**
 * The name a file gets in Files. Pasted things have no name of their own and their numbers start
 * again with each message: the date keeps "Pasted text 1" of today apart from yesterday's.
 */
export function uploadName(item: DraftItem<FileLike>, now: Date): string {
  if (!item.pasted) return item.file.name;
  const ext = /\.\w+$/.exec(item.file.name)?.[0] ?? `.${item.file.type.split("/")[1] ?? "bin"}`;
  const day = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
  return `${item.label} - ${day} ${two(now.getHours())}.${two(now.getMinutes())}${ext}`;
}

/** The message as it is sent: the words, then a line for each text kept aside. */
export function withReferences(
  text: string,
  items: DraftItem<FileLike>[],
  see: (label: string) => string,
): string {
  const refs = items.filter((i) => i.text !== undefined).map((i) => see(i.label));
  return [text.trim(), refs.join("\n")].filter(Boolean).join("\n\n");
}

/** How far over the limits a message is (0 when it fits). */
export function excess(message: string, items: DraftItem<FileLike>[]): { characters: number; files: number } {
  return {
    characters: Math.max(0, characters(message) - MAX_CHARACTERS),
    files: Math.max(0, items.length - MAX_ATTACHMENTS),
  };
}

/** `insert` in place of the selection, and where the cursor goes after it. */
export function insertAt(
  text: string,
  insert: string,
  start: number,
  end: number,
): { text: string; cursor: number } {
  const from = Math.min(Math.max(0, start), text.length);
  const to = Math.min(Math.max(from, end), text.length);
  return { text: text.slice(0, from) + insert + text.slice(to), cursor: from + insert.length };
}

/** Files read as text whatever type the system gives them (often none, or a wrong one). */
const TEXT_EXTENSION =
  /\.(txt|text|log|md|markdown|csv|tsv|json|jsonl|xml|ya?ml|toml|ini|conf|env|html?|css|scss|m?[jt]sx?|py|rb|rs|go|java|kt|c|h|cpp|hpp|cs|php|sh|sql|srt|vtt|ics|vcf|diff|patch)$/i;

/** How a file can be shown before it is sent. */
export function viewOf(file: { name: string; type: string }): "image" | "pdf" | "text" | null {
  // Pictures browsers draw; others (HEIC, TIFF) would show a broken image.
  if (/^image\/(png|jpeg|gif|webp|avif|bmp|svg\+xml)$/.test(file.type)) return "image";
  if (file.type === "application/pdf") return "pdf";
  if (/^text\/|^application\/(json|xml)$/.test(file.type) || TEXT_EXTENSION.test(file.name)) return "text";
  return null;
}

/** Words of somewhere else, as a message shows them. */
export const asQuote = (words: string): string =>
  words
    .trim()
    .split("\n")
    .map((line) => `> ${line.trimEnd()}`.trimEnd())
    .join("\n") + "\n\n";
