/**
 * How people look in the app (ADR-0067): their own picture, one of the drawn avatars shipped in
 * `public/avatars`, or their initials.
 */

import { isDrawn, type DrawnId } from "@bragnan/client/faces";

export { DRAWN, initials, isDrawn, type DrawnId } from "@bragnan/client/faces";

const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";

/** Where a drawn avatar is served (under the static demo's base path too). */
export function drawnSrc(id: DrawnId): string {
  return `${base}/avatars/${id}.svg`;
}

/**
 * Whether a person is shown by their initials: they have neither a picture nor a drawn avatar.
 * A button that shows them alone says them in its name (`Header`).
 */
export function showsInitials(
  avatar: { drawn?: string | null; picture_url?: string | null } | null | undefined,
) {
  return !avatar?.picture_url && !isDrawn(avatar?.drawn);
}

/** The pictures a person may upload, and how large they may be (the server checks again). */
export const PICTURE_TYPES = ["image/png", "image/jpeg", "image/webp"] as const;
export const MAX_PICTURE_BYTES = 10 * 1024 * 1024;

/** Why a file cannot be a picture (`not_image`, `too_large`), or null when it can. */
export function pictureProblem(file: { type: string; size: number }): "not_image" | "too_large" | null {
  if (!(PICTURE_TYPES as readonly string[]).includes(file.type)) return "not_image";
  if (file.size > MAX_PICTURE_BYTES) return "too_large";
  return null;
}
