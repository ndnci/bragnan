/**
 * What was dictated and is not written down yet: it stays on this phone until its words are there, even if the app is
 * closed. One folder for each dictation, among the temporary files, which no copy of the phone takes. Forgotten once
 * written, when the person deletes it or signs out, and after a week.
 */
import { Directory, File, Paths } from "expo-file-system";

export interface KeptVoice {
  id: string;
  language: string;
  /** What is written down already. */
  words: string;
  sounds: File[];
}
/** `whose`: the instance and the account: nobody else on this phone is shown them. */
type Note = { whose: string; language: string; words: string; at: number };

const WEEK_MS = 7 * 24 * 3_600_000;
const NOTE = "note.json";

const root = () => new Directory(Paths.cache, "dictation");

const drop = (what: File | Directory) => {
  if (what.exists) what.delete();
};

/** One dictation: its pieces are put here as they are recorded. */
export class Kept {
  private readonly folder: Directory;
  private count = 0;
  private readonly note: Note;

  constructor(
    readonly id: string,
    whose: string,
    language: string,
  ) {
    this.note = { whose, language, words: "", at: Date.now() };
    this.folder = new Directory(root(), id);
  }

  /** Puts a recording there, before anything else is recorded over it. */
  async add(file: File): Promise<File> {
    if (!this.folder.exists) this.folder.create({ intermediates: true, idempotent: true });
    const to = new File(this.folder, `${String(this.count++).padStart(4, "0")}.m4a`);
    await file.move(to);
    this.write();
    return to;
  }

  /** The words so far: the pieces they come from are not needed any more. */
  said(words: string, waiting: readonly File[]): void {
    // Dropped meanwhile.
    if (!this.folder.exists) return;
    this.note.words = words;
    this.write();
    const left = new Set(waiting.map((f) => f.uri));
    for (const f of this.folder.list())
      if (f instanceof File && f.name !== NOTE && !left.has(f.uri)) f.delete();
  }

  forget(): void {
    drop(this.folder);
  }

  private write(): void {
    new File(this.folder, NOTE).write(JSON.stringify(this.note));
  }
}

/** What waits for this person, the oldest first; what is older than a week goes. */
export async function keptVoices(whose: string): Promise<KeptVoice[]> {
  if (!root().exists) return [];
  const all: (KeptVoice & { at: number })[] = [];
  for (const folder of root().list()) {
    if (!(folder instanceof Directory)) continue;
    try {
      const note = JSON.parse(await new File(folder, NOTE).text()) as Note;
      const sounds = folder
        .list()
        .filter((f): f is File => f instanceof File && f.name !== NOTE)
        .sort((a, b) => a.name.localeCompare(b.name));
      if (Date.now() - note.at > WEEK_MS || (sounds.length === 0 && !note.words)) folder.delete();
      else if (note.whose === whose) all.push({ ...note, id: folder.name, sounds });
    } catch {
      // Half written when the app was closed: nothing can be made of it.
      drop(folder);
    }
  }
  return all.sort((a, b) => a.at - b.at);
}

export function forgetVoice(id: string): void {
  drop(new Directory(root(), id));
}

/** Everything of everyone: when somebody signs out. */
export function forgetVoices(): void {
  try {
    drop(root());
  } catch {
    // The phone cleans its temporary files by itself.
  }
}
