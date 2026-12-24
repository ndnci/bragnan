/** Cuts what the microphone gives into the things that were said, on their silences. Pure. */

const CHUNK_MS = 20;
/** What came just before the first sound: a first consonant is quiet. */
const BEFORE_MS = 400;
const PAUSE_MS = 700;
const SHORTEST_MS = 250;
/** Said without a pause for longer than this: cut here, and it goes on with the next one. */
const LONGEST_MS = 8000;
const QUIETEST_SPEECH = 0.008;
/** How much louder than the room a voice is. */
const ABOVE_THE_ROOM = 3;

export class Utterances {
  private readonly chunk: number;
  private rest = new Float32Array(0);
  /** The sound of the room: falls at once, rises slowly. */
  private room = QUIETEST_SPEECH;
  private kept: Float32Array[] = [];
  private speaking = false;
  private quiet = 0;
  private loud = 0;

  constructor(readonly rate: number) {
    this.chunk = Math.round((rate * CHUNK_MS) / 1000);
  }

  /** Whether somebody is speaking now. */
  get talking(): boolean {
    return this.speaking;
  }

  /** What was said since the last time, once it is over. */
  feed(samples: Float32Array): Float32Array[] {
    const all = new Float32Array(this.rest.length + samples.length);
    all.set(this.rest);
    all.set(samples, this.rest.length);
    const out: Float32Array[] = [];
    let at = 0;
    for (; at + this.chunk <= all.length; at += this.chunk) {
      const said = this.one(all.slice(at, at + this.chunk));
      if (said) out.push(said);
    }
    this.rest = all.slice(at);
    return out;
  }

  private one(chunk: Float32Array): Float32Array | null {
    let sum = 0;
    for (const x of chunk) sum += x * x;
    const level = Math.sqrt(sum / chunk.length);
    const voice = level > Math.max(QUIETEST_SPEECH, this.room * ABOVE_THE_ROOM);
    if (level < this.room) this.room = level;
    else if (!this.speaking) this.room += (level - this.room) * 0.02;
    else this.room *= 1.0005;

    this.kept.push(chunk);
    if (!this.speaking) {
      if (!voice) {
        if (this.kept.length > BEFORE_MS / CHUNK_MS) this.kept.shift();
        return null;
      }
      this.speaking = true;
      this.loud = 0;
    }
    if (voice) this.loud++;
    this.quiet = voice ? 0 : this.quiet + 1;
    const over = this.quiet * CHUNK_MS >= PAUSE_MS;
    if (!over && this.kept.length * CHUNK_MS < LONGEST_MS) return null;
    const enough = this.loud * CHUNK_MS >= SHORTEST_MS;
    const said = enough ? this.joined() : null;
    this.kept = [];
    this.speaking = false;
    this.quiet = 0;
    return said;
  }

  private joined(): Float32Array {
    const out = new Float32Array(this.kept.reduce((n, c) => n + c.length, 0));
    let at = 0;
    for (const c of this.kept) {
      out.set(c, at);
      at += c.length;
    }
    return out;
  }
}
