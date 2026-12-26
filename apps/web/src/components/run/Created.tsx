"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconDownload, IconFolderOpen } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { fileContentUrl } from "@/lib/api";
import type { CreatedMedia } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { officeKind, previewKind } from "../panels/files/format";
import { OfficePreview } from "../panels/files/OfficePreview";
import { SceneView } from "../scene/SceneView";

type Made = CreatedMedia["files"][number];

/** The images, videos, sounds and Office files the request created, under its answer, to see or play there. */
export function Created({ media }: { media: CreatedMedia[] }) {
  const t = useTranslations("run.created");
  if (media.length === 0) return null;
  return (
    <ul className="m-0 flex list-none flex-col gap-4 p-0" aria-label={t("title")} data-testid="run-created">
      {media.flatMap((m) =>
        m.files.map((f) => (
          <li key={f.id}>
            <Shown file={f} by={[m.model, m.service].filter(Boolean).join(" · ")} />
          </li>
        )),
      )}
    </ul>
  );
}

function Shown({ file: f, by }: { file: Made; by: string }) {
  const t = useTranslations("run");
  const tFiles = useTranslations("files");
  const openFile = useUi((s) => s.openFile);
  // Deleted from Files since: the answer stays, without an empty frame.
  const [gone, setGone] = useState(false);
  const src = fileContentUrl(f.id, {});
  const kind = previewKind(f.mime, f.name);
  const missing = () => setGone(true);
  return (
    <figure className="m-0 flex flex-col gap-2">
      {gone ? (
        <p className="m-0 rounded-xl border border-dashed border-line px-3 py-2 text-xs text-muted">
          {t("created.gone")}
        </p>
      ) : kind === "image" ? (
        // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
        <img
          src={src}
          alt={f.name}
          onError={missing}
          className="max-h-[min(520px,60vh)] w-fit max-w-full rounded-2xl object-contain"
        />
      ) : kind === "video" ? (
        <video
          src={src}
          controls
          playsInline
          preload="metadata"
          onError={missing}
          aria-label={f.name}
          className="max-h-[min(520px,60vh)] w-full rounded-2xl bg-black"
        />
      ) : kind === "audio" ? (
        <audio
          src={src}
          controls
          preload="metadata"
          onError={missing}
          aria-label={f.name}
          className="w-full"
        />
      ) : kind === "scene" ? (
        <SceneView file={f.id} label={f.name} />
      ) : kind === "office" ? (
        <div className="overflow-hidden rounded-2xl border border-line bg-surface">
          <OfficePreview src={src} name={f.name} kind={officeKind(f.mime)!} />
        </div>
      ) : null}
      <figcaption className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
        <span className="min-w-0 flex-1 basis-48 [overflow-wrap:anywhere]">
          <span className="text-ink">{f.name}</span>
          {by && ` · ${by}`}
        </span>
        {!gone && (
          <span className="flex items-center gap-1">
            <Button
              size="compact-xs"
              variant="subtle"
              leftSection={<IconFolderOpen size={14} aria-hidden="true" />}
              aria-label={`${t("openKind.file")}: ${f.name}`}
              onClick={() => openFile(f.id)}
            >
              {t("openKind.file")}
            </Button>
            <Tooltip label={tFiles("download")}>
              <ActionIcon
                component="a"
                href={fileContentUrl(f.id, { download: true })}
                download
                size="sm"
                variant="subtle"
                aria-label={`${tFiles("download")}: ${f.name}`}
              >
                <IconDownload size={14} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </span>
        )}
      </figcaption>
    </figure>
  );
}
