"use client";

import type { CSSProperties } from "react";
import { readyPath, VEILED, type PictureLooks } from "@bragnan/client/pagePicture";
import type { Page } from "@/lib/pages";

/** Where a photo that comes with Bragnan is served: by the web app itself, to anyone. */
export const readyUrl = (id: string, small = false) =>
  `${process.env.NEXT_PUBLIC_BASE_PATH ?? ""}${readyPath(id, small)}`;

/** Where the picture of a page is served: another picture has another address. */
export function behindUrl(page: Pick<Page, "id" | "picture">, small = false): string | null {
  const { picture } = page;
  if (picture?.ready) return readyUrl(picture.ready, small);
  return picture && !picture.gone ? `/api/v1/pages/${page.id}/picture/${picture.id}` : null;
}

/**
 * The picture behind a page (ADR-0266), under a veil of the colour of the theme. The words of the page are never on it alone:
 * the widgets have their own surface, and so has what is around them (`page-over`).
 */
export function Behind({ src, looks }: { src: string; looks: PictureLooks }) {
  return (
    <div
      aria-hidden="true"
      className="page-behind"
      data-testid="page-behind"
      data-fit={looks.fit}
      data-blurred={looks.blurred || undefined}
      style={{ "--behind": `url("${encodeURI(src)}")`, "--veil": VEILED[looks.veil] } as CSSProperties}
    />
  );
}
