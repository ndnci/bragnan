"use client";

import {
  ActionIcon,
  Anchor,
  Breadcrumbs,
  Button,
  FileButton,
  Progress,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import {
  IconCopy,
  IconDownload,
  IconFileImport,
  IconFolder,
  IconPencil,
  IconSearch,
  IconTrash,
  IconUpload,
  IconX,
} from "@tabler/icons-react";
import { isAsking } from "@bragnan/client/asking";
import { ApiError } from "@bragnan/sdk";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  driveContentUrl,
  driveKeys,
  uploadToDrive,
  useDeleteDriveItem,
  useDriveItems,
  useDriveSearch,
  useExportToDrive,
  useFiles,
  useImportFromDrive,
  useRenameDriveItem,
  type Drive,
  type DriveEntry,
  useDriveFolderNames,
} from "@/lib/api";
import { usePanelPage } from "@/lib/scrollMemory";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi, usePanelRoute } from "@/lib/store";
import { DisabledReason, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { FileIcon } from "./Rows";
import { formatBytes } from "./format";
import { Select } from "../../Select";

type Crumb = { id: string; name: string };

/** Notifications whose error says what the drive could not do (a folder, a Google document...). */
function useDriveNotify() {
  const tc = useTranslations();
  const notify = useNotify();
  return {
    ...notify,
    error: (e: unknown) => {
      const said = Object.values(fieldErrors(e, tc))[0];
      if (said) notify.warn(said);
      else notify.error(e);
    },
  };
}

/** A connected drive in Files (ADR-0072): browse, search, open, upload, rename, delete, copy both ways. */
export function DriveBrowser({ drive }: { drive: Drive }) {
  const t = useTranslations("drives.browser");
  const tc = useTranslations();
  const openSettings = useUi((s) => s.openSettings);
  const { trail: ids = [] } = usePanelRoute("files");
  const go = useUi((s) => s.go);
  const [opened, setOpened] = useState<Record<string, string>>({});
  const listed = useDriveFolderNames(drive.id, ids);
  // The address holds the folders' ids; some drives name them by their path.
  const trail: Crumb[] = ids.map((id) => ({
    id,
    name: opened[id] ?? listed[id] ?? (id.includes("/") ? id.split("/").filter(Boolean).at(-1) : null) ?? "…",
  }));
  const setTrail = (to: Crumb[]) => {
    setOpened((names) => ({ ...names, ...Object.fromEntries(to.map((c) => [c.id, c.name])) }));
    go({ panel: "files", drive: drive.id, trail: to.map((c) => c.id) });
  };
  const folder = ids.at(-1) ?? "";
  const [search, setSearch] = useState("");
  usePanelPage(2, folder || "top");
  const [q] = useDebouncedValue(search.trim(), 300);
  const items = useDriveItems(drive.id, folder);
  const found = useDriveSearch(drive.id, q);
  const list = q ? found : items;
  const writable = drive.access !== "read";
  const readOnly = writable ? null : t("readOnly");
  const needsSignIn = list.error instanceof ApiError && list.error.status === 409;

  return (
    <Card
      id="drive-title"
      title={q ? t("results", { q }) : (trail.at(-1)?.name ?? drive.label)}
      actions={!q && <Actions drive={drive} folder={folder} readOnly={readOnly} />}
    >
      <TextInput
        size="xs"
        value={search}
        onChange={(e) => setSearch(e.currentTarget.value)}
        placeholder={t("search")}
        aria-label={t("search")}
        leftSection={<IconSearch size={14} aria-hidden="true" />}
        rightSection={
          search && (
            <Tooltip label={t("clearSearch")}>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                aria-label={t("clearSearch")}
                onClick={() => setSearch("")}
              >
                <IconX size={14} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          )
        }
      />
      {!q && (
        <nav aria-label={t("path")}>
          <Breadcrumbs separator="›" separatorMargin={6} className="text-sm">
            <Anchor component="button" type="button" size="sm" onClick={() => setTrail([])}>
              {drive.label}
            </Anchor>
            {trail.map((c, i) => (
              <Anchor
                key={c.id}
                component="button"
                type="button"
                size="sm"
                onClick={() => setTrail(trail.slice(0, i + 1))}
              >
                {c.name}
              </Anchor>
            ))}
          </Breadcrumbs>
        </nav>
      )}
      {list.isLoading ? (
        <ListSkeleton />
      ) : list.error ? (
        <div className="flex flex-wrap items-center gap-3 text-sm">
          <span>{needsSignIn ? t("needsSignIn") : errorMessage(list.error, tc)}</span>
          {needsSignIn ? (
            <Button size="xs" variant="default" onClick={() => openSettings("drives")}>
              {t("openDrives")}
            </Button>
          ) : (
            <Button size="xs" variant="default" onClick={() => list.refetch()}>
              {tc("common.retry")}
            </Button>
          )}
        </div>
      ) : !list.data?.entries.length ? (
        <Empty>{t(q ? "noMatch" : "empty")}</Empty>
      ) : (
        <>
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={drive.label}>
            {list.data.entries.map((e) => (
              <EntryRow
                key={e.id}
                drive={drive}
                entry={e}
                readOnly={readOnly}
                onOpenFolder={() => {
                  setSearch("");
                  setTrail(q ? [{ id: e.id, name: e.name }] : [...trail, { id: e.id, name: e.name }]);
                }}
              />
            ))}
          </ul>
          {list.data.truncated && <p className="m-0 text-xs text-muted">{t("truncated")}</p>}
        </>
      )}
      <p className="m-0 text-xs text-muted">{t("hint")}</p>
    </Card>
  );
}

function Actions({ drive, folder, readOnly }: { drive: Drive; folder: string; readOnly: string | null }) {
  const t = useTranslations("drives.browser");
  const qc = useQueryClient();
  const notify = useDriveNotify();
  const [copying, setCopying] = useState(false);
  const [uploads, setUploads] = useState<{ name: string; progress: number }[]>([]);
  const upload = async (files: File[]) => {
    let done = 0;
    for (const file of files) {
      setUploads((u) => [...u, { name: file.name, progress: 0 }]);
      try {
        await uploadToDrive(drive.id, file, folder, (p) =>
          setUploads((u) => u.map((x) => (x.name === file.name ? { ...x, progress: p } : x))),
        );
        done += 1;
      } catch (e) {
        notify.error(e);
      }
      setUploads((u) => u.filter((x) => x.name !== file.name));
    }
    await qc.invalidateQueries({ queryKey: driveKeys.all });
    if (done > 0) notify.saved(t("uploaded", { count: done }));
  };
  return (
    <>
      {uploads.map((u) => (
        <Progress key={u.name} className="w-24" value={u.progress * 100} color="accent" aria-label={u.name} />
      ))}
      <DisabledReason reason={readOnly}>
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconCopy size={14} aria-hidden="true" />}
          disabled={!!readOnly}
          onClick={() => setCopying(true)}
        >
          {t("copyFromFiles")}
        </Button>
      </DisabledReason>
      <FileButton multiple onChange={(files) => void upload(files)}>
        {(props) => (
          <DisabledReason reason={readOnly}>
            <Button
              {...props}
              size="compact-sm"
              leftSection={<IconUpload size={14} aria-hidden="true" />}
              disabled={!!readOnly}
            >
              {t("upload")}
            </Button>
          </DisabledReason>
        )}
      </FileButton>
      <FormModal opened={copying} onClose={() => setCopying(false)} title={t("copyFromFiles")} size="md">
        <CopyFromFiles drive={drive} folder={folder} onDone={() => setCopying(false)} />
      </FormModal>
    </>
  );
}

function EntryRow({
  drive,
  entry: e,
  readOnly,
  onOpenFolder,
}: {
  drive: Drive;
  entry: DriveEntry;
  readOnly: string | null;
  onOpenFolder: () => void;
}) {
  const t = useTranslations("drives.browser");
  const tc = useTranslations("common");
  const format = useFormatter();
  const notify = useDriveNotify();
  const copy = useImportFromDrive();
  const remove = useDeleteDriveItem();
  const [renaming, setRenaming] = useState(false);
  const details = [
    e.modified
      ? t("modifiedOn", { date: format.dateTime(new Date(e.modified), { dateStyle: "medium" }) })
      : null,
    !e.folder && e.size != null ? formatBytes(e.size) : null,
  ].filter(Boolean);
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <span className="text-accent">
        {e.folder ? (
          <IconFolder size={18} stroke={1.6} aria-hidden="true" />
        ) : (
          <FileIcon mime={e.mime ?? ""} />
        )}
      </span>
      {e.folder ? (
        <button
          type="button"
          className="min-w-0 flex-1 basis-[180px] cursor-pointer text-start"
          onClick={onOpenFolder}
        >
          <span className="block truncate text-sm">{e.name}</span>
          {details.length > 0 && <span className="block text-xs text-muted">{details.join(" · ")}</span>}
        </button>
      ) : (
        <a
          className="min-w-0 flex-1 basis-[180px] text-start text-inherit no-underline"
          href={driveContentUrl(drive.id, e.id)}
          target="_blank"
          rel="noopener noreferrer"
        >
          <span className="block truncate text-sm">{e.name}</span>
          {details.length > 0 && <span className="block text-xs text-muted">{details.join(" · ")}</span>}
        </a>
      )}
      <div className="flex items-center gap-1">
        {!e.folder && (
          <>
            <Tooltip label={t("copyToFiles")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={t("copyToFilesNamed", { name: e.name })}
                data-does={t("copyToFiles")}
                loading={copy.isPending}
                onClick={() =>
                  copy.mutate(
                    { id: drive.id, item: e.id },
                    { onSuccess: () => notify.saved(t("copiedToFiles")), onError: notify.error },
                  )
                }
              >
                <IconFileImport size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t("download")}>
              <ActionIcon
                component="a"
                href={driveContentUrl(drive.id, e.id, true)}
                download
                variant="subtle"
                color="gray"
                aria-label={t("downloadNamed", { name: e.name })}
                data-does={t("download")}
              >
                <IconDownload size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </>
        )}
        <DisabledReason reason={readOnly}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("renameNamed", { name: e.name })}
            disabled={!!readOnly}
            onClick={() => setRenaming(true)}
          >
            <IconPencil size={16} aria-hidden="true" />
          </ActionIcon>
        </DisabledReason>
        <DisabledReason reason={readOnly}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("deleteNamed", { name: e.name })}
            disabled={!!readOnly}
            loading={remove.isPending}
            onClick={async () => {
              const message = t(e.folder ? "deleteFolderConfirm" : "deleteConfirm", { name: e.name });
              if (!(await confirmAction({ message, confirmLabel: tc("delete") }))) return;
              remove.mutate(
                { id: drive.id, item: e.id },
                { onSuccess: () => notify.saved(t("deleted")), onError: notify.error },
              );
            }}
          >
            <IconTrash size={16} aria-hidden="true" />
          </ActionIcon>
        </DisabledReason>
      </div>
      <FormModal opened={renaming} onClose={() => setRenaming(false)} title={t("rename")} size="md">
        <RenameItem drive={drive} entry={e} onDone={() => setRenaming(false)} />
      </FormModal>
    </li>
  );
}

function RenameItem({ drive, entry, onDone }: { drive: Drive; entry: DriveEntry; onDone: () => void }) {
  const t = useTranslations("drives.browser");
  const tc = useTranslations();
  const notify = useDriveNotify();
  const rename = useRenameDriveItem();
  const [name, setName] = useState(entry.name);
  const errs = fieldErrors(rename.error, tc);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("rename")}
      onSubmit={(ev) => {
        ev.preventDefault();
        rename.mutate(
          { id: drive.id, item: entry.id, name: name.trim() },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.some((f) => f.field === "name"))
                notify.error(err);
            },
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("name")}
        value={name}
        error={errs.name}
        onChange={(ev) => setName(ev.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!name.trim() || name.trim() === entry.name} loading={rename.isPending}>
          {t("rename")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Copies one of Bragnan's files into the drive's current folder. */
function CopyFromFiles({ drive, folder, onDone }: { drive: Drive; folder: string; onDone: () => void }) {
  const t = useTranslations("drives.browser");
  const notify = useDriveNotify();
  const copy = useExportToDrive();
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 250);
  const files = useFiles(q ? { q } : {});
  const [picked, setPicked] = useState<string | null>(null);
  const options = (files.data?.files ?? [])
    .filter((f) => f.scan_status !== "infected")
    .map((f) => ({ value: f.id, label: f.name }));
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("copyFromFiles")}
      onSubmit={(ev) => {
        ev.preventDefault();
        if (!picked) return;
        copy.mutate(
          { id: drive.id, file_id: picked, folder },
          {
            onSuccess: () => {
              notify.saved(t("copiedToDrive"));
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{t("copyFromFilesIntro")}</p>
      <Select
        label={t("file")}
        placeholder={t("pickFile")}
        searchValue={search}
        onSearchChange={setSearch}
        searching={search.trim() !== q || isAsking(files)}
        data={options}
        value={picked}
        onChange={setPicked}
        nothingFoundMessage={t("noFile")}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!picked} reason={t("pickFile")} loading={copy.isPending}>
          {t("copy")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
