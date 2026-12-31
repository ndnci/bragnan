/** The picture behind a page (ADR-0266), chosen and shown alike on the web and on the phone. */
import backgrounds from "../../../contracts/backgrounds.json";

export const FITS = ["fill", "whole", "repeat"] as const;
export const VEILS = ["light", "medium", "strong"] as const;
/** How much of the colour of the theme is over the picture. */
export const VEILED: Readonly<Record<string, number>> = { light: 0.2, medium: 0.45, strong: 0.7 };
/** What the server makes one from. */
export const PICTURE_TYPES: readonly string[] = ["image/png", "image/jpeg", "image/webp"];

/** The photos that come with Bragnan, free of rights: anyone uses one without bringing theirs. */
export const READY: readonly string[] = backgrounds.pictures.map((p) => p.id);
/** Where the web app of an instance serves one; `small` in a list or in a small picture of a page. */
export const readyPath = (id: string, small = false) =>
  `/backgrounds/${encodeURIComponent(id)}${small ? "-small" : ""}.webp`;

export interface PictureLooks {
  fit: string;
  blurred: boolean;
  veil: string;
}
interface Has {
  picture?: (PictureLooks & { id: string; ready?: string | null; gone?: boolean }) | null;
}

/** What is chosen: a file, one that is ready, the picture the page has, or none; and how it is shown. */
export interface PictureChoice extends PictureLooks {
  file: string | null;
  ready: string | null;
  /** The one the page has stays, unless another takes its place. */
  kept: boolean;
}

export const pictureOf = (page?: Has): PictureChoice => ({
  file: null,
  ready: page?.picture?.ready ?? null,
  kept: !!page?.picture && !page.picture.gone,
  fit: page?.picture?.fit ?? "fill",
  blurred: page?.picture?.blurred ?? false,
  veil: page?.picture?.veil ?? "medium",
});

/** What the server is asked for: a change, `null` to take the picture off, nothing when nothing changed. */
export function pictureChange(
  page: Has | undefined,
  now: PictureChoice,
): (PictureLooks & { file_id?: string; ready?: string }) | null | undefined {
  const { fit, blurred, veil } = now;
  const was = pictureOf(page);
  if (now.file) return { file_id: now.file, fit, blurred, veil };
  if (now.ready && now.ready !== was.ready) return { ready: now.ready, fit, blurred, veil };
  // One that is gone stays as it is, so that it comes back with its file; taking it off is another button.
  if (!now.kept && !now.ready) return was.kept ? null : undefined;
  return fit === was.fit && blurred === was.blurred && veil === was.veil ? undefined : { fit, blurred, veil };
}
