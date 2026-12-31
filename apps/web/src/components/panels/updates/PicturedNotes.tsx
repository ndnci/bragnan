"use client";

import "./PicturedNotes.css";
import { useComputedColorScheme } from "@mantine/core";
import { IconArrowsMaximize } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { Picture, type Shown } from "@/components/pictures/Picture";
import { Viewer } from "@/components/pictures/Viewer";
import type { Release } from "@/lib/api";
import { itemsOf, ReleaseNotes } from "@/lib/releaseNotes";

type Pictures = NonNullable<Release["pictures"]>;
type Shot = Pictures[number]["after"];
type Placed = { item: number; side: "before" | "after" | null; picture: Shown };

/**
 * The notes of a version with its pictures (ADR-0279), in the theme of the app: each under the item it shows,
 * what was there before beside what is there now. Pressed, one takes the screen and leads to the others.
 */
export function PicturedNotes({
  notes,
  pictures = [],
  place,
}: {
  notes: string;
  pictures?: Pictures;
  /** How many items the notes these pictures were made for have; null when the text has others. */
  place: number | null;
}) {
  const t = useTranslations("updates.pictures");
  const theme = useComputedColorScheme("light");
  const [at, setAt] = useState<number | null>(null);

  const shown = (shot: Shot, caption: string): Shown => {
    const { sha256, width, height } = shot[theme];
    return { src: `/api/v1/admin/updates/pictures/${sha256}`, caption, width, height };
  };
  // All of them in the order of the notes, as the viewer goes through them.
  const all = pictures.flatMap(({ item, caption, before, after }): Placed[] =>
    before
      ? [
          { item, side: "before", picture: shown(before, t("beforeOf", { caption })) },
          { item, side: "after", picture: shown(after, t("afterOf", { caption })) },
        ]
      : [{ item, side: null, picture: shown(after, caption) }],
  );
  // A translation has the same items as the notes; if one was lost, a picture would be under another.
  const placed = place !== null && itemsOf(notes) === place;

  const group = (item?: number) => {
    const here = all.flatMap((p, i) => (item === undefined || p.item === item ? [{ ...p, i }] : []));
    if (here.length === 0) return null;
    return (
      <div className="release-pictures">
        {here.map(({ side, picture, i }) => (
          <figure key={i} data-side={side ?? undefined}>
            {side && <figcaption>{t(side)}</figcaption>}
            <div
              className="release-picture"
              data-tall={(picture.height ?? 0) > (picture.width ?? 0) || undefined}
            >
              <Picture key={picture.src} picture={picture} onOpen={() => setAt(i)} />
              <span className="release-picture-larger" aria-hidden="true">
                <IconArrowsMaximize size={15} />
              </span>
            </div>
          </figure>
        ))}
      </div>
    );
  };

  return (
    <>
      <ReleaseNotes notes={notes} under={placed ? group : undefined} />
      {!placed && group()}
      {all.length > 0 && <Viewer pictures={all.map((p) => p.picture)} at={at} onAt={setAt} />}
    </>
  );
}
