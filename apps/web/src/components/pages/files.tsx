"use client";

import { SegmentedControl, Switch, UnstyledButton } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconFileOff, IconFolder, IconFolderFilled, IconFolders } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { isAsking } from "@bragnan/client/asking";
import { folderPaths } from "@bragnan/client/folders";
import type { TileConfig } from "@bragnan/client/pages";
import { fileContentUrl, useFile, useFiles, useFolders } from "@/lib/api";
import { useUi } from "@/lib/store";
import { Explorer } from "../explorer/Explorer";
import type { Place } from "../explorer/Side";
import { FileIcon } from "../panels/files/Rows";
import { formatBytes } from "../panels/files/format";
import { TileSkeleton } from "./Waiting";
import { Select } from "../Select";
import { useCurrentWorkspace } from "../WorkspaceIcon";
import { Failed } from "./parts";

/** The folder an explorer of a page was left on, kept on this device. */
const lastKey = (tile: string) => `bragnan.page.folder.${tile}`;

function lastOf(tile: string): Place | undefined {
  try {
    const kept = localStorage.getItem(lastKey(tile));
    return kept === null ? undefined : { view: "all", folder: kept || undefined };
  } catch {
    return undefined;
  }
}
function keepLast(tile: string, place: Place) {
  try {
    if (place.view === "all") localStorage.setItem(lastKey(tile), place.folder ?? "");
  } catch {
    /* storage unavailable: it opens on the folder that was chosen */
  }
}

/** The explorer of Files, on a page (ADR-0276): on the folder chosen for it, or on the one left last. */
export function FolderTile({ id, config }: { id: string; config: TileConfig }) {
  const go = useUi((s) => s.go);
  const mine = useCurrentWorkspace()?.id;
  const start: Place = { view: "all", folder: config.folder_id };
  const [moved, setMoved] = useState<Place | undefined>(() => (config.last ? lastOf(id) : undefined));
  const place = moved ?? start;
  // The folder may be in a space the person shares: its places and its tree are those of that space.
  const opened = useFiles(place.folder ? { folder_id: place.folder } : {});
  // In the trash it is no longer a folder to work in, except for who looks at the trash itself.
  const trashed = place.view !== "trash" && !opened.isPlaceholderData && !!opened.data?.folder?.deleted_at;
  const gone = trashed || (opened.isError && place.folder !== undefined);
  if (gone && moved && moved.folder !== start.folder) setMoved(undefined);
  if (gone) return opened.isError ? <Failed error={opened.error} /> : <Gone />;
  if (place.folder && !opened.data) return <TileSkeleton kind="folder" />;
  return (
    <Explorer
      workspace={(place.folder && opened.data?.workspace_id) || mine}
      place={place}
      onPlace={(to) => {
        setMoved(to);
        if (config.last) keepLast(id, to);
      }}
      onFile={(file, editing) => go({ panel: "files", file, edit: editing || undefined })}
    />
  );
}

/** One file or one folder within reach: a press opens it. */
export function FileTile({ config }: { config: TileConfig }) {
  return config.file_id ? (
    <OneFile id={config.file_id} />
  ) : config.folder_id ? (
    <OneFolder id={config.folder_id} />
  ) : null;
}

const CARD =
  "flex h-full min-h-0 w-full flex-col items-center justify-center gap-2 rounded-xl p-2 text-center hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]";

function Gone() {
  const t = useTranslations("pages.file");
  return (
    <p className="m-0 flex h-full items-center justify-center gap-2 text-sm text-muted">
      <IconFileOff size={18} aria-hidden="true" />
      {t("gone")}
    </p>
  );
}

function OneFile({ id }: { id: string }) {
  const go = useUi((s) => s.go);
  const format = useFormatter();
  const file = useFile(id);
  if (file.isError || file.data?.deleted_at) return <Gone />;
  if (!file.data) return <TileSkeleton kind="file" />;
  const { name, mime, size, updated_at, scan_status } = file.data;
  return (
    <UnstyledButton className={CARD} onClick={() => go({ panel: "files", file: id })}>
      {mime.startsWith("image/") && scan_status !== "infected" ? (
        // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
        <img
          src={fileContentUrl(id)}
          alt=""
          loading="lazy"
          className="min-h-0 max-w-full flex-1 rounded-lg object-contain"
        />
      ) : (
        <span className="text-accent">
          <FileIcon mime={mime} size={44} />
        </span>
      )}
      <span className="line-clamp-2 w-full text-sm font-medium break-words" dir="auto">
        {name}
      </span>
      <span className="text-xs text-muted">
        {formatBytes(size)} · {format.dateTime(new Date(updated_at), { dateStyle: "medium" })}
      </span>
    </UnstyledButton>
  );
}

function OneFolder({ id }: { id: string }) {
  const t = useTranslations("files.explorer");
  const go = useUi((s) => s.go);
  const listing = useFiles({ folder_id: id });
  const folder = listing.data?.folder;
  if (listing.isError || folder?.deleted_at) return <Gone />;
  if (!folder) return <TileSkeleton kind="file" />;
  return (
    <UnstyledButton className={CARD} onClick={() => go({ panel: "files", folder: id })}>
      <IconFolderFilled size={52} className="text-accent" aria-hidden="true" />
      <span className="line-clamp-2 w-full text-sm font-medium break-words" dir="auto">
        {folder.name}
      </span>
      <span className="text-xs text-muted">{t("holds", { count: folder.items })}</span>
    </UnstyledButton>
  );
}

interface FieldProps {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}
const ROOT = "root";

/** The folders of the person, each with its way; `root` adds all of the files. */
function FolderSelect({
  label,
  description,
  root,
  value,
  error,
  onChange,
}: {
  label: string;
  description?: string;
  root?: boolean;
  value?: string;
  error?: string;
  onChange: (folder: string | undefined) => void;
}) {
  const t = useTranslations("files");
  const tt = useTranslations("pages.tile");
  const folders = useFolders();
  return (
    <Select
      data-autofocus
      label={label}
      description={description}
      placeholder={tt("folderChoose")}
      nothingFoundMessage={tt("folderNone")}
      allowDeselect={false}
      value={value ?? (root ? ROOT : null)}
      error={error}
      data={[
        ...(root
          ? [{ value: ROOT, label: t("root"), icon: <IconFolders size={16} aria-hidden="true" /> }]
          : []),
        ...folderPaths(folders.data ?? []).map((d) => ({
          ...d,
          icon: <IconFolder size={16} aria-hidden="true" />,
        })),
      ]}
      onChange={(v) => onChange(v && v !== ROOT ? v : undefined)}
    />
  );
}

export function FolderFields({ config, errors, onChange }: FieldProps) {
  const t = useTranslations("pages.tile");
  return (
    <>
      <FolderSelect
        root
        label={t("folder")}
        description={t("folderAbout")}
        value={config.folder_id}
        error={errors.folder_id}
        onChange={(folder_id) =>
          onChange({ ...(folder_id && { folder_id }), ...(config.last && { last: true }) })
        }
      />
      <Switch
        label={t("last")}
        description={t("lastAbout")}
        checked={!!config.last}
        onChange={(e) =>
          onChange({
            ...(config.folder_id && { folder_id: config.folder_id }),
            ...(e.currentTarget.checked && { last: true }),
          })
        }
      />
    </>
  );
}

export function FileFields({ config, errors, onChange }: FieldProps) {
  const t = useTranslations("pages.tile");
  const [what, setWhat] = useState<"file" | "folder">(config.folder_id ? "folder" : "file");
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 200);
  const found = useFiles(q ? { q } : { recent: true });
  const chosen = useFile(config.file_id ?? null).data;
  const files = found.data?.files ?? [];
  const all = chosen && !files.some((f) => f.id === chosen.id) ? [chosen, ...files] : files;
  return (
    <>
      <SegmentedControl
        className="self-start"
        size="xs"
        aria-label={t("what")}
        value={what}
        data={[
          { value: "file", label: t("file") },
          { value: "folder", label: t("folder") },
        ]}
        onChange={(v) => {
          setWhat(v as "file" | "folder");
          onChange({});
        }}
      />
      {what === "folder" ? (
        <FolderSelect
          label={t("folder")}
          value={config.folder_id}
          error={errors.folder_id}
          onChange={(folder_id) => onChange(folder_id ? { folder_id } : {})}
        />
      ) : (
        <Select
          data-autofocus
          label={t("file")}
          description={t("fileAbout")}
          placeholder={t("fileChoose")}
          nothingFoundMessage={t("fileNone")}
          allowDeselect={false}
          filter={() => true}
          searchValue={search}
          onSearchChange={setSearch}
          searching={search.trim() !== q || isAsking(found)}
          value={config.file_id ?? null}
          error={errors.file_id}
          data={all.map((f) => ({ value: f.id, label: f.name, icon: <FileIcon mime={f.mime} size={16} /> }))}
          onChange={(file_id) => onChange(file_id ? { file_id } : {})}
        />
      )}
    </>
  );
}
