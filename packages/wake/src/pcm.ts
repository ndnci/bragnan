/** The sound of a phone's microphone, on its way to the page that listens: 16-bit samples, as text. */

export function toText(data: ArrayBuffer): string {
  const bytes = new Uint8Array(data);
  let raw = "";
  for (let at = 0; at < bytes.length; at += 4096)
    raw += String.fromCharCode(...bytes.subarray(at, at + 4096));
  return btoa(raw);
}

/** Samples between -1 and 1, whatever the order of bytes of this device. */
export function toSamples(text: string): Float32Array<ArrayBuffer> {
  const raw = atob(text);
  const samples = new Float32Array(raw.length >> 1);
  for (let i = 0; i < samples.length; i++) {
    const both = raw.charCodeAt(i * 2) | (raw.charCodeAt(i * 2 + 1) << 8);
    samples[i] = (both >= 0x8000 ? both - 0x10000 : both) / 0x8000;
  }
  return samples;
}
