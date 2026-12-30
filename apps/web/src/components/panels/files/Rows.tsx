"use client";

import { ActionIcon, Button, TextInput, Tooltip } from "@mantine/core";
import {
  IconDownload,
  IconFile,
  IconFileSpreadsheet,
  IconFileText,
  IconFileTypeDocx,
  IconFileTypePdf,
  IconFileTypePpt,
  IconFileZip,
  IconFolder,
  IconMovie,
  IconMusic,
  IconPencil,
  IconPhoto,
  IconRestore,
  IconStar,
  IconStarFilled,
  IconTrash,
  IconTrashX,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  fileContentUrl,
  useDeleteFileForever,
  useRestoreFile,
  useRestoreFolder,
  useSetFileFavorite,
  useTrashFile,
  useTrashFolder,
  useUpdateFolder,
  type FileEntry,
  type Folder,
} from "@/lib/api";
import { InfoBadge, WordBadge } from "../../Explain";
import { useNotify } from "../ui";
import { formatBytes, officeKind } from "./format";
import { useBeforeDeleting } from "./FileUses";

export function FileIcon({ mime, size = 18 }: { mime: string; size?: number }) {
  const props = { size, stroke: 1.6, "aria-hidden": true } as const;
  if (mime.startsWith("image/")) return <IconPhoto {...props} />;
  if (mime.startsWith("video/")) return <IconMovie {...props} />;
  if (mime.startsWith("audio/")) return <IconMusic {...props} />;
  if (mime === "application/pdf") return <IconFileTypePdf {...props} />;
  const office = officeKind(mime);
  if (office === "word") return <IconFileTypeDocx {...props} />;
  if (office === "sheets") return <IconFileSpreadsheet {...props} />;
  if (office === "slides") return <IconFileTypePpt {...props} />;
  if (mime.startsWith("text/")) return <IconFileText {...props} />;
  if (mime.includes("zip") || mime.includes("compressed") || mime.includes("tar"))
    return <IconFileZip {...props} />;
  return <IconFile {...props} />;
}

/** Badges shared by the list and the details: who made it and its malware scan state. */
export function FileBadges({ file }: { file: FileEntry }) {
  const t = useTranslations("files");
  const source = (file.provenance as { source?: string } | null)?.source;
  return (
    <>
      {(source === "agent" || source === "created") && (
        <InfoBadge info={t("byAgentInfo")} size="xs" variant="light" color="accent">
          {t("byAgent")}
        </InfoBadge>
      )}
      {file.scan_status === "infected" && (
        <InfoBadge info={t("scanInfo.infected")} size="xs" variant="light" color="red">
          {t("scan.infected")}
        </InfoBadge>
      )}
      {file.scan_status === "pending" && (
        <InfoBadge info={t("scanInfo.pending")} size="xs" variant="light" color="yellow">
          {t("scan.pending")}
        </InfoBadge>
      )}
    </>
  );
}

export function FileRow({ file: f, trash, onOpen }: { file: FileEntry; trash: boolean; onOpen: () => void }) {
  const t = useTranslations("files");
  const format = useFormatter();
  const notify = useNotify();
  const favorite = useSetFileFavorite();
  const toTrash = useTrashFile();
  const restore = useRestoreFile();
  const forever = useDeleteFileForever();
  const before = useBeforeDeleting();
  const when = new Date(trash && f.deleted_at ? f.deleted_at : f.updated_at);
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <span className="text-accent">
        <FileIcon mime={f.mime} />
      </span>
      <button type="button" className="words cursor-pointer text-start" onClick={onOpen}>
        <span className="block truncate text-sm">{f.name}</span>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          <span>
            {t(trash ? "deletedOn" : "modifiedOn", { date: format.dateTime(when, { dateStyle: "medium" }) })}
          </span>
          <span aria-hidden="true">·</span>
          <span>{formatBytes(f.size)}</span>
          {f.versions > 1 && (
            <>
              <span aria-hidden="true">·</span>
              <span>{t("versionsCount", { count: f.versions })}</span>
            </>
          )}
          {f.tags.map((tag) => (
            <WordBadge key={tag} size="xs" variant="outline" color="gray">
              {tag}
            </WordBadge>
          ))}
          <FileBadges file={f} />
        </span>
      </button>
      <div className="flex items-center gap-1">
        {trash ? (
          f.can_edit && (
            <>
              <Tooltip label={t("restore")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("restoreNamed", { name: f.name })}
                  data-does={t("restore")}
                  loading={restore.isPending}
                  onClick={() => restore.mutate(f.id, { onError: notify.error })}
                >
                  <IconRestore size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
              <Tooltip label={t("deleteForever")}>
                <ActionIcon
                  variant="subtle"
                  color="red"
                  aria-label={t("deleteForeverNamed", { name: f.name })}
                  data-does={t("deleteForever")}
                  loading={forever.isPending}
                  onClick={async () => {
                    const asked = {
                      message: await before(t("deleteForeverConfirm", { name: f.name }), { file: f.id }),
                      confirmLabel: t("deleteForever"),
                    };
                    if (await confirmAction(asked)) {
                      forever.mutate(f.id, { onError: notify.error });
                    }
                  }}
                >
                  <IconTrashX size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </>
          )
        ) : (
          <>
            <Tooltip label={f.favorite ? t("unfavorite") : t("favorite")}>
              <ActionIcon
                variant="subtle"
                color={f.favorite ? "yellow" : "gray"}
                aria-label={t(f.favorite ? "unfavoriteNamed" : "favoriteNamed", { name: f.name })}
                data-does={f.favorite ? t("unfavorite") : t("favorite")}
                aria-pressed={f.favorite}
                onClick={() =>
                  favorite.mutate({ id: f.id, favorite: !f.favorite }, { onError: notify.error })
                }
              >
                {f.favorite ? (
                  <IconStarFilled size={16} aria-hidden="true" />
                ) : (
                  <IconStar size={16} aria-hidden="true" />
                )}
              </ActionIcon>
            </Tooltip>
            {f.scan_status !== "infected" && (
              <Tooltip label={t("download")}>
                <ActionIcon
                  component="a"
                  href={fileContentUrl(f.id, { download: true })}
                  download
                  variant="subtle"
                  color="gray"
                  aria-label={t("downloadNamed", { name: f.name })}
                  data-does={t("download")}
                >
                  <IconDownload size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            )}
            {f.can_edit && (
              <Tooltip label={t("trash")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("trashNamed", { name: f.name })}
                  data-does={t("trash")}
                  loading={toTrash.isPending}
                  onClick={() =>
                    toTrash.mutate(f.id, {
                      onError: notify.error,
                      onSuccess: () => notify.saved(t("trashed")),
                    })
                  }
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            )}
          </>
        )}
      </div>
    </li>
  );
}

export function FolderRow({
  folder: d,
  trash,
  onOpen,
}: {
  folder: Folder;
  trash: boolean;
  onOpen: () => void;
}) {
  const t = useTranslations("files");
  const notify = useNotify();
  const rename = useUpdateFolder();
  const toTrash = useTrashFolder();
  const restore = useRestoreFolder();
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState(d.name);
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <span className="text-accent">
        <IconFolder size={18} stroke={1.6} aria-hidden="true" />
      </span>
      {editing ? (
        <form
          className="flex min-w-0 flex-1 items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            rename.mutate(
              { id: d.id, name: name.trim() },
              { onSuccess: () => setEditing(false), onError: notify.error },
            );
          }}
        >
          <TextInput
            className="flex-1"
            size="xs"
            autoFocus
            value={name}
            onChange={(e) => setName(e.currentTarget.value)}
            aria-label={t("folderName")}
          />
          <Button size="xs" type="submit" loading={rename.isPending}>
            {t("save")}
          </Button>
          <Button size="xs" variant="subtle" color="gray" onClick={() => setEditing(false)}>
            {t("cancel")}
          </Button>
        </form>
      ) : trash ? (
        <span className="min-w-0 flex-1 truncate text-sm">{d.name}</span>
      ) : (
        <button
          type="button"
          className="min-w-0 flex-1 cursor-pointer truncate text-start text-sm"
          onClick={onOpen}
        >
          {d.name}
        </button>
      )}
      {!editing && (
        <div className="flex items-center gap-1">
          {trash ? (
            <Tooltip label={t("restore")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={t("restoreNamed", { name: d.name })}
                data-does={t("restore")}
                loading={restore.isPending}
                onClick={() => restore.mutate(d.id, { onError: notify.error })}
              >
                <IconRestore size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          ) : (
            <>
              <Tooltip label={t("rename")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("renameNamed", { name: d.name })}
                  data-does={t("rename")}
                  onClick={() => {
                    setName(d.name);
                    setEditing(true);
                  }}
                >
                  <IconPencil size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
              <Tooltip label={t("trash")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("trashNamed", { name: d.name })}
                  data-does={t("trash")}
                  loading={toTrash.isPending}
                  onClick={() =>
                    toTrash.mutate(d.id, {
                      onError: notify.error,
                      onSuccess: () => notify.saved(t("trashed")),
                    })
                  }
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </>
          )}
        </div>
      )}
    </li>
  );
}
