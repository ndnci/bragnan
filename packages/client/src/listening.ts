/** When a recording of the person's voice ends by itself (VO-001). Pure, for the web and the phone. */
import { heard } from "./speech";
import { SILENCE_LEVEL } from "./waveform";

const SPEECH_LEVEL = 0.04;
const PAUSE_MS = 1500;
const NOTHING_HEARD_MS = 8000;
/** Five minutes: a server without a graphics card still turns them into text in time. */
const MAX_MS = 300_000;

export class Listener {
  /** Speech was heard: a recording that ends by itself without any is dropped. */
  heard = false;
  /** The level could not be read at times: what was recorded may hold words that nobody measured. */
  unmeasured = false;
  private lastSound: number;
  /** Since when it waits for a first word. */
  private since: number;

  /** With `pauses`, a silence ends it: nobody has to press anything in a conversation. */
  constructor(
    private readonly started: number,
    private readonly pauses: boolean,
  ) {
    this.lastSound = started;
    this.since = started;
  }

  /**
   * What the microphone measures now (0 to 1), `null` when it cannot be read: a silence and a level that is not
   * measured are not the same. True when it is time to stop.
   */
  over(level: number | null, now: number): boolean {
    if (level === null) {
      this.unmeasured = true;
      this.lastSound = this.since = now;
      return now - this.started > MAX_MS;
    }
    if (level > SPEECH_LEVEL) this.heard = true;
    if (level > SILENCE_LEVEL) this.lastSound = now;
    return (
      now - this.started > MAX_MS ||
      (this.pauses && this.heard && now - this.lastSound > PAUSE_MS) ||
      (this.pauses && !this.heard && now - this.since > NOTHING_HEARD_MS)
    );
  }
}

/** A piece is long enough to be cut at a pause: what turns it into text works on half a minute at a time. */
const PIECE_MS = 15_000;
/** No pause came: any short silence will do. */
const HURRY_MS = 22_000;
/** Cut wherever it is: a longer piece would take as much work as two. */
const PIECE_MAX_MS = 28_000;
const GAP_MS = 350;
const SHORT_GAP_MS = 120;

/**
 * Where a long recording is cut, so that its beginning is turned into text while the person still speaks: in a
 * silence, or a word would be cut in two.
 */
export class Cutter {
  /** Something was heard in this piece, or nobody measured it. */
  sound = false;
  private lastSound: number;

  constructor(private began: number) {
    this.lastSound = began;
  }

  /** True when the piece ends here. */
  over(level: number | null, now: number): boolean {
    if (level === null || level > SILENCE_LEVEL) {
      this.sound = true;
      this.lastSound = now;
    }
    const [long, quiet] = [now - this.began, now - this.lastSound];
    return (
      long >= PIECE_MAX_MS ||
      (long >= HURRY_MS && quiet >= SHORT_GAP_MS) ||
      (long >= PIECE_MS && quiet >= GAP_MS)
    );
  }

  /** The next piece begins. */
  restart(now: number): void {
    this.began = this.lastSound = now;
    this.sound = false;
  }
}

/** Before a piece that failed is tried again: the server may only have been busy. */
const AGAIN_MS = 1_500;

/**
 * The pieces of one recording, turned into text one after the other, in their order. The sound of a piece is let go
 * only once its words are there. One that fails is tried again by itself, once, in smaller parts: what is too much for
 * a slow server at once is not in several times. When these fail too, `words` can be asked again and goes on from there.
 */
export class Pieces<Sound> {
  private under: Promise<void> | null = null;
  /** What failed once already, and its parts. */
  private readonly failed = new Set<Sound>();

  constructor(
    private readonly write: (sound: Sound) => Promise<string>,
    /** After each piece: the words so far, and the pieces that still wait. */
    private readonly onWords: (words: string, waiting: readonly Sound[]) => void = () => undefined,
    /** What was said before the first piece. */
    private said = "",
    private readonly waiting: Sound[] = [],
    /** The same sound in smaller parts, in their order. */
    private readonly smaller: (sound: Sound) => Promise<Sound[]> = async (sound) => [sound],
    private readonly againMs = AGAIN_MS,
  ) {}

  /** The words that are there so far. */
  get known(): string {
    return this.said;
  }

  /** The pieces whose words are not there yet. */
  get left(): readonly Sound[] {
    return this.waiting;
  }

  /** What still waits is let go: nothing more is asked for it. */
  drop(): void {
    this.waiting.length = 0;
  }

  add(sound: Sound): void {
    this.waiting.push(sound);
    // One that failed twice is tried again with the piece that follows, and at the end: never by itself.
    void this.work().catch(() => undefined);
  }

  /** All the words, once the last piece is written down. Fails like the piece that failed. */
  async words(): Promise<string> {
    // What is under way may fail on its own: it is asked again, once.
    await this.under?.catch(() => undefined);
    await this.work();
    return this.said;
  }

  private work(): Promise<void> {
    this.under ??= this.each().finally(() => {
      this.under = null;
    });
    return this.under;
  }

  private async each(): Promise<void> {
    while (this.waiting.length > 0) {
      const sound = this.waiting[0]!;
      let words: string;
      try {
        words = await this.write(sound);
      } catch (e) {
        if (this.failed.has(sound)) throw e;
        await new Promise((go) => setTimeout(go, this.againMs));
        const parts = await this.smaller(sound).catch(() => [sound]);
        // Dropped meanwhile.
        if (this.waiting[0] !== sound) return;
        this.waiting.splice(0, 1, ...parts);
        for (const part of parts) this.failed.add(part);
        continue;
      }
      this.waiting.shift();
      this.said = heard([this.said, words]);
      this.onWords(this.said, this.waiting);
    }
  }
}

/** Before the first words are asked for, and between two times at least. */
const PREVIEW_MS = 2_000;
/** A server that takes longer than this is too slow to follow somebody who speaks: it is left to the real work. */
const PREVIEW_LATE_MS = 3_000;
/** It works for somebody else: asked again a little later, without waiting in line. */
const PREVIEW_BUSY_MS = 5_000;

/**
 * The words of the piece being recorded, shown while the person speaks (ADR-0287). Only something to look at: the piece
 * is written down whole once it ends, and its words replace these. It never slows that down: one is asked at a time,
 * less often the longer it takes, and not at all from a server that cannot follow.
 */
export class Preview<Sound> {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private over = false;

  constructor(
    /** What is recorded so far of the piece under way; `null` when there is nothing yet, or nothing new. */
    private readonly soFar: () => Sound | null,
    private readonly write: (sound: Sound) => Promise<string>,
    private readonly onWords: (words: string) => void,
    /** Whether a failure only says that the server is busy. */
    private readonly busy: (e: unknown) => boolean = () => false,
  ) {
    this.after(PREVIEW_MS);
  }

  stop(): void {
    this.over = true;
    clearTimeout(this.timer);
  }

  private after(ms: number): void {
    if (!this.over) this.timer = setTimeout(() => void this.look(), ms);
  }

  private async look(): Promise<void> {
    const sound = this.soFar();
    if (!sound) return this.after(PREVIEW_MS / 4);
    const began = Date.now();
    try {
      const words = await this.write(sound);
      if (this.over) return;
      this.onWords(words);
    } catch (e) {
      return this.busy(e) ? this.after(PREVIEW_BUSY_MS) : this.stop();
    }
    const took = Date.now() - began;
    if (took > PREVIEW_LATE_MS) this.stop();
    else this.after(Math.max(PREVIEW_MS, took * 2));
  }
}
