"use client";

import { useTranslations } from "next-intl";
import { useFile } from "@/lib/api";
import { SceneView } from "../scene/SceneView";

/** A 3D object of the person's files, to turn around (ADR-0298). */
export function SceneTile({ id, title }: { id: string; title: string | null }) {
  const t = useTranslations("pages.file");
  const file = useFile(id);
  if (file.isError || file.data?.deleted_at) return <p className="m-0 text-sm text-muted">{t("gone")}</p>;
  return (
    <div className="page-scene">
      {/* Read again once the file has another version. */}
      <SceneView
        key={file.data?.current_version}
        file={id}
        version={file.data?.current_version}
        label={title ?? file.data?.name}
      />
    </div>
  );
}
