"use client";

import { Button, Progress, Tooltip } from "@mantine/core";
import { IconRestore, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { useDrives, useEmptyTrash, useFileSorting, useMe, useStorageUsage } from "@/lib/api";
import { usePanelPage } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { type RouteOf } from "@/lib/routes";
import { DisabledReason } from "../Explain";
import { Explorer } from "../explorer/Explorer";
import { useCurrentWorkspace, useWorkspaceLabel } from "../WorkspaceIcon";
import { DriveBrowser } from "./files/DriveBrowser";
import { FileDetails } from "./files/FileDetails";
import { useBeforeDeleting } from "./files/FileUses";
import { Sorting } from "./files/Sorting";
import { formatBytes } from "./files/format";
import { useNotify } from "./ui";

/**
 * Files (S-002/S-003/S-005): the explorer of the workspace open on this device (chosen in the avatar's menu), a file with its
 * versions, tags and share links, the drives and the sorting rules.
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
  const sorting = useFileSorting(workspace);
  const waiting = sorting.data?.filter((a) => a.status === "suggested").length ?? 0;

  usePanelPage(1, focus ?? (source ? `drive/${source}` : `${view}/${view === "all" ? (folder ?? "") : ""}`));

  if (focus) {
    return (
      <FileDetails
        id={focus}
        editing={!!edit}
        onEdit={(on) => go({ panel: "files", file: focus, edit: on || undefined })}
        onClose={() => go(from)}
        onOpenFolder={(id) => go({ panel: "files", folder: id ?? undefined })}
      />
    );
  }

  const drive = source ? drives.data?.drives.find((d) => d.id === source) : undefined;
  const openSorting = () => go({ panel: "files", view: "sorting" });
  return (
    <div className="flex min-h-full flex-col gap-4">
      <section
        className="flex flex-1 flex-col gap-4 rounded-2xl border border-line bg-bg p-3 @container"
        aria-label={t("title")}
      >
        {view === "all" && !folder && !drive && waiting > 0 && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-xs">
            <span>{t("sorting.waiting", { count: waiting })}</span>
            <Button size="xs" variant="light" color="accent" onClick={openSorting}>
              {t("sorting.review")}
            </Button>
          </div>
        )}
        <Explorer
          workspace={workspace}
          rootName={rootName}
          place={view === "sorting" ? { view: "all" } : { view, folder }}
          onPlace={(to) =>
            go({ panel: "files", view: to.view === "all" ? undefined : to.view, folder: to.folder })
          }
          onFile={(file, editing) => go({ panel: "files", file, edit: editing || undefined })}
          sorting={{ open: view === "sorting", waiting }}
          onSorting={openSorting}
          drive={drive?.id}
          trashAction={(nothing) => <EmptyTrash empty={nothing} workspace={workspace} />}
        >
          {drive ? (
            <DriveBrowser key={drive.id} drive={drive} />
          ) : view === "sorting" ? (
            <Sorting workspace={workspace} />
          ) : undefined}
        </Explorer>
      </section>
      <UsageBar />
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
