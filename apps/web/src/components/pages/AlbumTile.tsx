"use client";

import { useTranslations } from "next-intl";
import { useFiles } from "@/lib/api";
import { Gallery } from "../answer/views/drawn";
import { TileSkeleton } from "./Waiting";
import { Failed } from "./parts";

/** Pictures of one album drawn at once: the others are in its folder. */
const DRAWN = 60;

/** The pictures of a folder, the last one first (ADR-0288). */
export function AlbumTile({ folder }: { folder: string }) {
  const t = useTranslations("pages.album");
  const found = useFiles({ folder_id: folder });
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="album" />;
  const pictures = found.data.files
    .filter((f) => f.mime.startsWith("image/"))
    .sort((a, b) => b.created_at.localeCompare(a.created_at));
  if (pictures.length === 0) return <p className="m-0 text-sm text-muted">{t("none")}</p>;
  return (
    <>
      <Gallery items={pictures.slice(0, DRAWN).map((f) => ({ file: f.id }))} />
      {pictures.length > DRAWN && (
        <p className="m-0 mt-2 text-xs text-muted">{t("more", { shown: DRAWN, total: pictures.length })}</p>
      )}
    </>
  );
}
