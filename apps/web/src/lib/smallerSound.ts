import { quietCuts, wavOf } from "@bragnan/client/sound";

/** What speech is understood at. */
const RATE = 16_000;
/** A part that even a slow server writes down in time. */
const PART_S = 10;

/** A recording cut in its silences into parts of about ten seconds; alone when it is short, or cannot be read here. */
export async function smallerSound(audio: Blob): Promise<Blob[]> {
  let sound: AudioBuffer;
  try {
    // Read at once in the rate asked for.
    sound = await new OfflineAudioContext(1, 1, RATE).decodeAudioData(await audio.arrayBuffer());
  } catch {
    return [audio];
  }
  const samples = sound.getChannelData(0);
  const cuts = quietCuts(samples, sound.sampleRate, PART_S);
  if (cuts.length === 0) return [audio];
  return [...cuts, samples.length].map(
    (to, i) =>
      new Blob([wavOf(samples.subarray(cuts[i - 1] ?? 0, to), sound.sampleRate)], { type: "audio/wav" }),
  );
}
