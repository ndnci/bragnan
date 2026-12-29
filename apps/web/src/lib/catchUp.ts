/** What was written before comes at once: nothing new for this long, and it is all there, when nothing says its end. */
const PAUSE = 120;
/** A server that says nothing: what is known is shown all the same. */
const LONGEST = 3_000;
/** A server that said it would say the end, and is not heard any more. */
const SILENCE = 10_000;

/**
 * Where a stream begins with all that happened before: it is read first and shown whole, not lived again piece by
 * piece. `show` is called once, when what comes next happens now.
 */
export class CatchUp {
  private pause: ReturnType<typeof setTimeout> | undefined;
  private readonly longest: ReturnType<typeof setTimeout> | undefined;
  private told = false;

  constructor(
    private readonly show: () => void,
    /** Nothing happened before: it was just asked. */
    public done = false,
  ) {
    if (!done) this.longest = setTimeout(() => this.end(), LONGEST);
  }

  /** The end will be said: a pause on the way is no end. */
  expect(): void {
    this.told = true;
    clearTimeout(this.longest);
    this.heard();
  }

  /** Something was read. */
  heard(): void {
    if (this.done) return;
    clearTimeout(this.pause);
    this.pause = setTimeout(() => this.end(), this.told ? SILENCE : PAUSE);
  }

  /** What was read says that all of it is there. */
  end(): void {
    if (this.done) return;
    this.stop();
    this.done = true;
    this.show();
  }

  stop(): void {
    clearTimeout(this.pause);
    clearTimeout(this.longest);
  }
}
