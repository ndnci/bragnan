/** When a recording of the person's voice ends by itself (VO-001). Pure, for the web and the phone. */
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
