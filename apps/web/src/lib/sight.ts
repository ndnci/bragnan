/**
 * What the person shows during a talk (ADR-0204): their camera or their screen, looked at once a second, and sent only
 * when it changed. Each picture is paid for, and a talk keeps them all.
 */

export type Sight = "camera" | "screen";

export class SightError extends Error {
  constructor(readonly reason: "denied" | "unavailable") {
    super(reason);
  }
}

/** The longest side of a picture that is sent: enough to read a page on a screen. */
const LONGEST = 1280;
/** The server takes no larger one (`PICTURE` in crates/agent/src/talks.rs). */
const LARGEST = 600 * 1024;
const EVERY = 1000;
/** The side of the small grey picture that two moments are compared by. */
const SMALL = 24;

/** What this browser can show. A phone has no screen to share. */
export function canShow(sight: Sight): boolean {
  const media = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
  return sight === "camera" ? !!media?.getUserMedia : !!media?.getDisplayMedia;
}

/** Opens what is to be shown; none when the person changed their mind. The camera behind a phone comes first. */
export async function openSight(sight: Sight, front = false): Promise<MediaStream | null> {
  try {
    if (sight === "screen")
      return await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: 5 }, audio: false });
    return await navigator.mediaDevices.getUserMedia({
      video: { facingMode: front ? "user" : "environment", width: { ideal: LONGEST } },
    });
  } catch (e) {
    const refused = e instanceof DOMException && e.name === "NotAllowedError";
    // The list of windows has a button to leave it, which is told the same way as a refusal.
    if (refused && sight === "screen") return null;
    throw new SightError(refused ? "denied" : "unavailable");
  }
}

/** The size a picture is sent at, whole and never larger than it is. */
export function sizeOf(width: number, height: number): { width: number; height: number } {
  const by = Math.min(1, LONGEST / Math.max(width, height, 1));
  return { width: Math.round(width * by), height: Math.round(height * by) };
}

/** Whether two small pictures (red, green, blue, opacity) differ by more than the grain of a camera. */
export function changed(before: Uint8ClampedArray | null, now: Uint8ClampedArray): boolean {
  if (!before || before.length !== now.length) return true;
  let some = 0;
  let sum = 0;
  for (let i = 0; i < now.length; i += 4) {
    const by =
      Math.abs(now[i]! - before[i]!) +
      Math.abs(now[i + 1]! - before[i + 1]!) +
      Math.abs(now[i + 2]! - before[i + 2]!);
    sum += by;
    // A menu that opens or a line that is written changes one place a lot.
    if (by > 60) some += 1;
  }
  return some > 0 || sum / (now.length / 4) > 12;
}

async function jpeg(canvas: HTMLCanvasElement): Promise<Blob | null> {
  for (const quality of [0.75, 0.5, 0.3]) {
    const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", quality));
    if (!blob || blob.size <= LARGEST) return blob;
  }
  return null;
}

async function base64(blob: Blob): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000)
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

/** Looks at what a video plays until it is told to stop, and gives each picture that changed. */
export function watch(video: HTMLVideoElement, send: (jpeg: string) => void): () => void {
  const small = document.createElement("canvas");
  small.width = small.height = SMALL;
  const glance = small.getContext("2d", { willReadFrequently: true });
  const large = document.createElement("canvas");
  const picture = large.getContext("2d");
  let before: Uint8ClampedArray | null = null;
  let busy = false;
  let open = true;
  const look = async () => {
    if (busy || !glance || !picture || !video.videoWidth) return;
    glance.drawImage(video, 0, 0, SMALL, SMALL);
    const now = glance.getImageData(0, 0, SMALL, SMALL).data;
    if (!changed(before, now)) return;
    busy = true;
    try {
      const { width, height } = sizeOf(video.videoWidth, video.videoHeight);
      large.width = width;
      large.height = height;
      picture.drawImage(video, 0, 0, width, height);
      const blob = await jpeg(large);
      const text = blob && (await base64(blob));
      if (!text || !open) return;
      before = now;
      send(text);
    } finally {
      busy = false;
    }
  };
  const timer = setInterval(() => void look(), EVERY);
  return () => {
    open = false;
    clearInterval(timer);
  };
}
