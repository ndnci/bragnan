"use client";

import {
  ActionIcon,
  Anchor,
  Breadcrumbs,
  Button,
  FileButton,
  Progress,
  SegmentedControl,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import {
  IconCloudPlus,
  IconFilePlus,
  IconFolder,
  IconFolderPlus,
  IconRestore,
  IconSearch,
  IconTrash,
  IconUpload,
  IconX,
} from "@tabler/icons-react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState, useSyncExternalStore } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  fileKeys,
  uploadFile,
  useCreateFolder,
  useDrives,
  useEmptyTrash,
  useFiles,
  useFileSorting,
  useMe,
  useStorageUsage,
  type Drive,
  type FileQuery,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { usePanelPage } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { type RouteOf } from "@/lib/routes";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useCurrentWorkspace, useWorkspaceLabel } from "../WorkspaceIcon";
import { DriveIcon } from "./DrivesSettings";
import { DriveBrowser } from "./files/DriveBrowser";
import { FileDetails } from "./files/FileDetails";
import { FileRow, FolderRow } from "./files/Rows";
import { Sorting } from "./files/Sorting";
import { formatBytes } from "./files/format";
import { Card, Empty, useNotify, ListSkeleton } from "./ui";
import { useBeforeDeleting } from "./files/FileUses";
import { Select } from "../Select";

type View = "all" | "favorites" | "trash" | "sorting";

type Upload = { key: string; name: string; progress: number; error?: unknown };

/**
 * Files (S-002/S-003/S-005): folders, uploads, versions, favorites and tags, the trash, share links
 * and sorting rules, of the workspace open on this device (chosen in the avatar's menu).
 */
export default function FilesPanel() {
  const workspace = useCurrentWorkspace();
  const { data: me } = useMe();
  const label = useWorkspaceLabel();
  // Another workspace starts at its own root.
  return (
    <Files
      key={workspace?.id ?? ""}
      workspace={workspace?.id}
      // With a single workspace there is nothing to tell apart: its root is "All files".
      rootName={workspace && (me?.workspaces.length ?? 0) > 1 ? label(workspace) : undefined}
    />
  );
}

function Files({ workspace, rootName }: { workspace?: string; rootName?: string }) {
  const t = useTranslations("files");
  const at = usePanelRoute("files");
  const go = useUi((s) => s.go);
  const { file: focus, edit } = at;
  // An open file takes the place of the folder or the view it was opened from.
  const [from, setFrom] = useState<RouteOf<"files">>({ panel: "files" });
  if (!focus && from !== at) setFrom(at);
  const { drive: source, folder, view = "all" } = focus ? from : at;
  const drives = useDrives();
  // "All files" goes back to the folder that was left for the trash or the favorites.
  const [left, setLeft] = useState<string | undefined>();
  if (!focus && !source && view === "all" && left !== folder) setLeft(folder);
  const setView = (v: View) => go({ panel: "files", view: v, folder: v === "all" ? left : undefined });
  const setFolder = (id?: string) => go({ panel: "files", folder: id });
  const setFocus = (file: string) => go({ panel: "files", file });
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 250);

  const where: FileQuery =
    view === "trash"
      ? { trash: true }
      : view === "favorites"
        ? { favorites: true }
        : view === "sorting"
          ? {}
          : q
            ? { q }
            : { folder_id: folder };
  const query: FileQuery = workspace ? { ...where, workspace_id: workspace } : where;
  const list = useFiles(query);
  const sorting = useFileSorting(list.data?.workspace_id);
  const suggestions = sorting.data?.filter((a) => a.status === "suggested").length ?? 0;

  usePanelPage(1, focus ?? (source ? `drive/${source}` : `${view}/${view === "all" ? (folder ?? "") : ""}`));

  if (focus) {
    return (
      <FileDetails
        id={focus}
        editing={!!edit}
        onEdit={(on) => go({ panel: "files", file: focus, edit: on || undefined })}
        onClose={() => go(from)}
        onOpenFolder={(id) => {
          setSearch("");
          setFolder(id ?? undefined);
        }}
      />
    );
  }

  const drive = source ? drives.data?.drives.find((d) => d.id === source) : undefined;
  if (drive) {
    return (
      <div className="flex flex-col gap-4">
        <Sources drives={drives.data?.drives ?? []} />
        <DriveBrowser key={drive.id} drive={drive} />
      </div>
    );
  }

  const listing = list.data;
  const empty = listing && listing.folders.length === 0 && listing.files.length === 0;
  const inFolder = view === "all" && !q;

  return (
    <div className="flex flex-col gap-4">
      <Sources drives={drives.data?.drives ?? []} />
      <Card
        id="files-title"
        title={
          view !== "all"
            ? t(`views.${view}`)
            : q
              ? t("results", { q })
              : (listing?.folder?.name ?? rootName ?? t("root"))
        }
        actions={inFolder && <Actions folder={folder} workspace={listing?.workspace_id} />}
      >
        <div className="flex flex-wrap items-center gap-3">
          <SegmentedControl
            data-views
            size="xs"
            value={view}
            onChange={(v) => setView(v as View)}
            data={[
              { value: "all", label: t("views.all") },
              { value: "favorites", label: t("views.favorites") },
              { value: "trash", label: t("views.trash") },
              {
                value: "sorting",
                label: suggestions > 0 ? t("views.sortingCount", { count: suggestions }) : t("views.sorting"),
              },
            ]}
            aria-label={t("views.label")}
          />
          {view === "all" && (
            <TextInput
              className="min-w-[180px] flex-1"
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
          )}
          {view === "trash" && <EmptyTrash empty={!!empty} workspace={listing?.workspace_id} />}
        </div>

        {view === "all" && !q && !folder && suggestions > 0 && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-xs">
            <span>{t("sorting.waiting", { count: suggestions })}</span>
            <Button size="xs" variant="light" color="accent" onClick={() => setView("sorting")}>
              {t("sorting.review")}
            </Button>
          </div>
        )}

        {inFolder && listing && (
          <nav aria-label={t("path")}>
            <Breadcrumbs separator="›" separatorMargin={6} className="text-sm">
              <Anchor component="button" type="button" size="sm" onClick={() => setFolder(undefined)}>
                {rootName ?? t("root")}
              </Anchor>
              {listing.path.map((p) => (
                <Anchor key={p.id} component="button" type="button" size="sm" onClick={() => setFolder(p.id)}>
                  {p.name}
                </Anchor>
              ))}
              {listing.folder && <span className="text-sm">{listing.folder.name}</span>}
            </Breadcrumbs>
          </nav>
        )}

        {view === "sorting" ? null : (
          <DropZone
            folder={inFolder ? folder : undefined}
            workspace={listing?.workspace_id}
            enabled={inFolder}
          >
            {!listing ? (
              <ListSkeleton />
            ) : empty ? (
              <Empty>
                {t(
                  view === "trash"
                    ? "emptyTrash"
                    : view === "favorites"
                      ? "emptyFavorites"
                      : q
                        ? "noMatch"
                        : "empty",
                )}
              </Empty>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
                {listing.folders.map((f) => (
                  <FolderRow key={f.id} folder={f} trash={view === "trash"} onOpen={() => setFolder(f.id)} />
                ))}
                {listing.files.map((f) => (
                  <FileRow key={f.id} file={f} trash={view === "trash"} onOpen={() => setFocus(f.id)} />
                ))}
              </ul>
            )}
          </DropZone>
        )}
      </Card>
      {view === "sorting" && <Sorting workspace={listing?.workspace_id} />}
      <UsageBar />
    </div>
  );
}

/** Where the files come from: Bragnan's own files, or one of the connected drives (ADR-0072). */
function Sources({ drives }: { drives: Drive[] }) {
  const t = useTranslations("files.sources");
  const { drive: source } = usePanelRoute("files");
  const go = useUi((s) => s.go);
  const openSettings = useUi((s) => s.openSettings);
  const current = drives.find((d) => d.id === source);
  if (drives.length === 0) {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2 px-1 text-xs text-muted">
        <span>{t("none")}</span>
        <Button
          size="compact-xs"
          variant="subtle"
          color="accent"
          leftSection={<IconCloudPlus size={14} aria-hidden="true" />}
          onClick={() => openSettings("drives")}
        >
          {t("connect")}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex items-center gap-2 px-1">
      <Select
        size="xs"
        className="min-w-0 flex-1 sm:max-w-xs"
        aria-label={t("label")}
        allowDeselect={false}
        value={current?.id ?? "bragnan"}
        onChange={(v) => go({ panel: "files", drive: v && v !== "bragnan" ? v : undefined })}
        data={[
          { value: "bragnan", label: t("bragnan"), icon: <IconFolder size={14} aria-hidden="true" /> },
          ...drives.map((d) => ({
            value: d.id,
            label: d.label,
            icon: <DriveIcon kind={d.kind} size={14} />,
          })),
        ]}
      />
      <Button
        size="xs"
        variant="subtle"
        color="gray"
        leftSection={<IconCloudPlus size={14} aria-hidden="true" />}
        onClick={() => openSettings("drives")}
      >
        {t("manage")}
      </Button>
    </div>
  );
}

function Actions({ folder, workspace }: { folder?: string; workspace?: string }) {
  const t = useTranslations("files");
  const [naming, setNaming] = useState(false);
  const [writing, setWriting] = useState(false);
  const uploads = useUploads();

  return (
    <>
      <Button
        size="compact-sm"
        variant="default"
        leftSection={<IconFolderPlus size={14} aria-hidden="true" />}
        onClick={() => setNaming(true)}
      >
        {t("newFolder")}
      </Button>
      <Button
        size="compact-sm"
        variant="default"
        leftSection={<IconFilePlus size={14} aria-hidden="true" />}
        onClick={() => setWriting(true)}
      >
        {t("editor.newFile")}
      </Button>
      <FileButton multiple onChange={(files) => uploads.start(files, { folder, workspace })}>
        {(props) => (
          <Button
            {...props}
            data-guide="files.upload"
            size="compact-sm"
            leftSection={<IconUpload size={14} aria-hidden="true" />}
          >
            {t("upload")}
          </Button>
        )}
      </FileButton>
      <FormModal opened={naming} onClose={() => setNaming(false)} title={t("newFolder")} size="md">
        <NewFolder folder={folder} workspace={workspace} onDone={() => setNaming(false)} />
      </FormModal>
      <FormModal opened={writing} onClose={() => setWriting(false)} title={t("editor.newFile")} size="md">
        <NewFile folder={folder} workspace={workspace} onCancel={() => setWriting(false)} />
      </FormModal>
    </>
  );
}

function NewFolder({
  folder,
  workspace,
  onDone,
}: {
  folder?: string;
  workspace?: string;
  onDone: () => void;
}) {
  const t = useTranslations("files");
  const notify = useNotify();
  const create = useCreateFolder();
  const [name, setName] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("newFolder")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!name.trim()) return;
        create.mutate(
          { name: name.trim(), parent_id: folder ?? null, workspace_id: workspace ?? null },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("folderName")}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!name.trim()} loading={create.isPending}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** An empty text file, open to be written at once. Its name says how it is edited. */
function NewFile({
  folder,
  workspace,
  onCancel,
}: {
  folder?: string;
  workspace?: string;
  onCancel: () => void;
}) {
  const t = useTranslations("files");
  const tc = useTranslations();
  const notify = useNotify();
  const qc = useQueryClient();
  const go = useUi((s) => s.go);
  const [name, setName] = useState("");
  const create = useMutation({
    mutationFn: () => {
      const typed = name.trim();
      return uploadFile(new Blob([]), {
        // A name without an extension is a note.
        name: typed.includes(".") ? typed : `${typed}.txt`,
        folder_id: folder,
        workspace_id: workspace,
      });
    },
    onSuccess: async (file) => {
      await qc.invalidateQueries({ queryKey: fileKeys.all });
      go({ panel: "files", file: file.id, edit: true });
    },
    onError: (e) => {
      if (!fieldErrors(e, tc).name) notify.error(e);
    },
  });
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("editor.newFile")}
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim()) create.mutate();
      }}
    >
      <TextInput
        data-autofocus
        label={t("fields.name")}
        description={t("editor.nameHint")}
        placeholder="notes.md"
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={fieldErrors(create.error, tc).name}
      />
      <FormActions onCancel={onCancel}>
        <SubmitButton disabled={!name.trim()} loading={create.isPending}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

const NO_UPLOADS: Upload[] = [];
const noUploads = () => NO_UPLOADS;

/** Uploads in progress, shared by the button and the drop zone. */
const uploadStore = (() => {
  let listeners: (() => void)[] = [];
  let items: Upload[] = [];
  return {
    get: () => items,
    set: (next: Upload[]) => {
      items = next;
      listeners.forEach((l) => l());
    },
    subscribe: (l: () => void) => {
      listeners.push(l);
      return () => {
        listeners = listeners.filter((x) => x !== l);
      };
    },
  };
})();

function useUploads() {
  const t = useTranslations("files");
  const qc = useQueryClient();
  const notify = useNotify();
  const update = (key: string, patch: Partial<Upload>) =>
    uploadStore.set(uploadStore.get().map((u) => (u.key === key ? { ...u, ...patch } : u)));
  return {
    start: async (files: File[], target: { folder?: string; workspace?: string }) => {
      const batch = files.map((f, i) => ({ key: `${Date.now()}-${i}-${f.name}`, name: f.name, progress: 0 }));
      uploadStore.set([...uploadStore.get(), ...batch]);
      let done = 0;
      for (const [i, file] of files.entries()) {
        const key = batch[i]?.key ?? "";
        try {
          await uploadFile(
            file,
            { name: file.name, folder_id: target.folder, workspace_id: target.workspace },
            (p) => update(key, { progress: p }),
          );
          done += 1;
          uploadStore.set(uploadStore.get().filter((u) => u.key !== key));
        } catch (e) {
          update(key, { error: e });
          notify.error(e);
        }
        await qc.invalidateQueries({ queryKey: fileKeys.all });
      }
      if (done > 0) notify.saved(t("uploaded", { count: done }));
    },
  };
}

function UploadList() {
  const t = useTranslations("files");
  const tc = useTranslations();
  const items = useSyncExternalStore(uploadStore.subscribe, uploadStore.get, noUploads);
  if (items.length === 0) return null;
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("uploads")}>
      {items.map((u) => (
        <li
          key={u.key}
          className="flex items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-sm"
        >
          <span className="min-w-0 flex-1 truncate">{u.name}</span>
          {u.error ? (
            <>
              <InfoBadge variant="light" color="red" info={errorMessage(u.error, tc)}>
                {t("uploadFailed")}
              </InfoBadge>
              <Tooltip label={t("dismiss")}>
                <ActionIcon
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={t("dismiss")}
                  onClick={() => uploadStore.set(uploadStore.get().filter((x) => x.key !== u.key))}
                >
                  <IconX size={14} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </>
          ) : (
            <Progress
              className="w-32"
              value={u.progress * 100}
              color="accent"
              aria-label={t("progress", { name: u.name })}
            />
          )}
        </li>
      ))}
    </ul>
  );
}

function DropZone({
  folder,
  workspace,
  enabled,
  children,
}: {
  folder?: string;
  workspace?: string;
  enabled: boolean;
  children: React.ReactNode;
}) {
  const t = useTranslations("files");
  const uploads = useUploads();
  const [over, setOver] = useState(false);
  return (
    <div
      className={`flex flex-col gap-3 rounded-xl ${over ? "outline-2 outline-dashed outline-accent" : ""}`}
      onDragOver={(e) => {
        if (!enabled || !e.dataTransfer.types.includes("Files")) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        if (!enabled) return;
        e.preventDefault();
        setOver(false);
        const files = [...e.dataTransfer.files];
        if (files.length) void uploads.start(files, { folder, workspace });
      }}
    >
      <UploadList />
      {children}
      {enabled && <p className="m-0 text-xs text-muted">{t("dropHint")}</p>}
    </div>
  );
}

function EmptyTrash({ empty: nothing, workspace }: { empty: boolean; workspace?: string }) {
  const t = useTranslations("files");
  const notify = useNotify();
  const empty = useEmptyTrash();
  const before = useBeforeDeleting();
  return (
    <DisabledReason reason={nothing ? t("trashIsEmpty") : null}>
      <Button
        size="compact-sm"
        variant="default"
        color="red"
        leftSection={<IconTrash size={14} aria-hidden="true" />}
        disabled={nothing}
        loading={empty.isPending}
        onClick={async () => {
          const message = await before(t("emptyTrashConfirm"), { trash: workspace });
          if (await confirmAction({ message, confirmLabel: t("emptyTrashAction") })) {
            empty.mutate(workspace, {
              onError: notify.error,
              onSuccess: () => notify.saved(t("trashEmptied")),
            });
          }
        }}
      >
        {t("emptyTrashAction")}
      </Button>
    </DisabledReason>
  );
}

function UsageBar() {
  const t = useTranslations("files");
  const usage = useStorageUsage();
  if (!usage.data) return null;
  const { used, quota, in_trash } = usage.data;
  const pct = quota ? Math.min(100, (used / quota) * 100) : 0;
  return (
    <div className="flex flex-col gap-2 px-1" aria-label={t("usage.label")}>
      <div className="flex flex-wrap justify-between gap-2 text-xs text-muted">
        <span>
          {quota
            ? t("usage.ofQuota", { used: formatBytes(used), quota: formatBytes(quota) })
            : t("usage.unlimited", { used: formatBytes(used) })}
        </span>
        {in_trash > 0 && (
          <span className="flex items-center gap-1">
            <IconRestore size={12} aria-hidden="true" />
            {t("usage.inTrash", { size: formatBytes(in_trash) })}
          </span>
        )}
      </div>
      {quota ? (
        <Tooltip label={`${Math.round(pct)}%`}>
          <Progress value={pct} color={pct > 90 ? "red" : "accent"} size="sm" aria-label={t("usage.label")} />
        </Tooltip>
      ) : null}
    </div>
  );
}
