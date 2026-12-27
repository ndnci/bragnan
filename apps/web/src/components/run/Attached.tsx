"use client";

import { Tooltip, UnstyledButton } from "@mantine/core";
import { IconFile, IconMovie, IconMusic, IconPaperclip } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useRequest } from "@/lib/api";
import { useUi } from "@/lib/store";
import { GoneFile } from "../answer/GoneFile";
import { Picture } from "../pictures/Picture";
import { Viewer } from "../pictures/Viewer";
import "../pictures/pictures.css";

const iconOf = (mime: string) =>
  mime.startsWith("video/") ? IconMovie : mime.startsWith("audio/") ? IconMusic : IconFile;

const CHIP =
  "inline-flex max-w-full items-center gap-1 rounded-lg bg-surface-2 px-2 py-1 text-start [overflow-wrap:anywhere]";

/**
 * The files sent with a request: its pictures, larger with a press, and the others by their name, opened in Files.
 * Until the server has said what they are, their names.
 */
export function Attached({
  runId,
  names,
}: {
  runId: string;
  /** Of a request sent from here: none means that nothing is asked. Unknown for one opened later. */
  names?: string[];
}) {
  const t = useTranslations("run");
  const tv = useTranslations("views");
  const openFile = useUi((s) => s.openFile);
  const [open, setOpen] = useState<number | null>(null);
  const none = names?.length === 0;
  const { data } = useRequest(none ? undefined : runId);
  if (none) return null;
  const files = data?.files;
  if (!files) {
    if (!names) return null;
    return (
      <ul className="sent-files text-xs text-muted" aria-label={t("attached")}>
        {names.map((name, i) => (
          <li key={`${name}-${i}`} className={CHIP}>
            <IconPaperclip size={12} className="shrink-0" aria-hidden="true" />
            {name}
          </li>
        ))}
      </ul>
    );
  }
  const pictures = files.filter((f) => !f.gone && f.mime.startsWith("image/"));
  const others = files.filter((f) => f.gone || !f.mime.startsWith("image/"));
  return (
    <>
      {pictures.length > 0 && (
        <ul className="sent-files" aria-label={t("attached")} data-alone={files.length === 1 || undefined}>
          {pictures.map((f, i) => (
            <li key={f.id}>
              <Picture picture={{ file: f.id, caption: f.name }} small onOpen={() => setOpen(i)} />
            </li>
          ))}
        </ul>
      )}
      {others.length > 0 && (
        <ul className="sent-files text-xs text-muted" aria-label={t("attached")}>
          {others.map((f) => {
            const Icon = iconOf(f.mime);
            if (f.gone)
              return (
                <li key={f.id}>
                  <GoneFile id={f.id} name={f.name} mime={f.mime} at={f.deleted_at ?? undefined} />
                </li>
              );
            return (
              <li key={f.id}>
                <Tooltip label={tv("openTitle", { title: f.name })}>
                  <UnstyledButton className={CHIP} onClick={() => openFile(f.id)}>
                    <Icon size={14} className="shrink-0" aria-hidden="true" />
                    <span className="text-xs">{f.name}</span>
                  </UnstyledButton>
                </Tooltip>
              </li>
            );
          })}
        </ul>
      )}
      <Viewer pictures={pictures.map((f) => ({ file: f.id, caption: f.name }))} at={open} onAt={setOpen} />
    </>
  );
}
