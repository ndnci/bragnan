/** The waits between two tries, in milliseconds: then it is over, and the reason is told. */
const WAITS = [400, 1_500, 4_000];

/** Loads something that a poor connection may lose on the way: tried again a few times, never without end. */
export async function persevere<T>(load: () => Promise<T>, waits: readonly number[] = WAITS): Promise<T> {
  for (const wait of waits) {
    try {
      return await load();
    } catch {
      await new Promise((done) => setTimeout(done, wait));
    }
  }
  return load();
}
