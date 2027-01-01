import { quietCuts, wavOf } from "@bragnan/client/sound";

/** What speech is understood at. */
const RATE = 16_000;
/** A part that even a slow server writes down in time. */
const PART_S = 10;

/** The sound itself, at once in the rate asked for; null when it cannot be read here. */
async function read(audio: Blob): Promise<AudioBuffer | null> {
  try {
    return await new OfflineAudioContext(1, 1, RATE).decodeAudioData(await audio.arrayBuffer());
  } catch {
    return null;
  }
}

/** How many seconds a recording lasts, when it can be read here: what records it does not write it down. */
export async function secondsOf(audio: Blob): Promise<number | undefined> {
  const sound = await read(audio);
  return sound ? Math.max(1, Math.round(sound.duration)) : undefined;
}

/** A recording cut in its silences into parts of about ten seconds; alone when it is short, or cannot be read here. */
export async function smallerSound(audio: Blob): Promise<Blob[]> {
  const sound = await read(audio);
  if (!sound) return [audio];
  const samples = sound.getChannelData(0);
  const cuts = quietCuts(samples, sound.sampleRate, PART_S);
  if (cuts.length === 0) return [audio];
  return [...cuts, samples.length].map(
    (to, i) =>
      new Blob([wavOf(samples.subarray(cuts[i - 1] ?? 0, to), sound.sampleRate)], { type: "audio/wav" }),
  );
}
