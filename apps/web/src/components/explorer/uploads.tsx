"use client";

import { ActionIcon, Progress, Tooltip } from "@mantine/core";
import { IconX } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useSyncExternalStore } from "react";
import { fileKeys, uploadFile, type FileEntry } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { InfoBadge } from "../Explain";
import { useNotify } from "../panels/ui";

type Upload = { key: string; name: string; progress: number; error?: unknown };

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

export function useUploads() {
  const t = useTranslations("files");
  const qc = useQueryClient();
  const notify = useNotify();
  const update = (key: string, patch: Partial<Upload>) =>
    uploadStore.set(uploadStore.get().map((u) => (u.key === key ? { ...u, ...patch } : u)));
  return {
    /** The files as they are once there: those that were refused are not among them. */
    start: async (files: File[], target: { folder?: string; workspace?: string }): Promise<FileEntry[]> => {
      const batch = files.map((f, i) => ({ key: `${Date.now()}-${i}-${f.name}`, name: f.name, progress: 0 }));
      uploadStore.set([...uploadStore.get(), ...batch]);
      const done: FileEntry[] = [];
      for (const [i, file] of files.entries()) {
        const key = batch[i]?.key ?? "";
        try {
          done.push(
            await uploadFile(
              file,
              { name: file.name, folder_id: target.folder, workspace_id: target.workspace },
              (p) => update(key, { progress: p }),
            ),
          );
          uploadStore.set(uploadStore.get().filter((u) => u.key !== key));
        } catch (e) {
          update(key, { error: e });
          notify.error(e);
        }
        await qc.invalidateQueries({ queryKey: fileKeys.all });
      }
      if (done.length > 0) notify.saved(t("uploaded", { count: done.length }));
      return done;
    },
  };
}

export function UploadList() {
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
