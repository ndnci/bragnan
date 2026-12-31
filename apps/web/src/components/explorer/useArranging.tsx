"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { confirmAction } from "@/components/Confirm";
import { useArrangeFiles, type ArrangedFiles, type ArrangeFiles } from "@/lib/api";
import { Explained } from "../Explain";
import { FormModal } from "../FormModal";
import { useBeforeDeleting } from "../panels/files/FileUses";
import { useNotify } from "../panels/ui";
import type { Item } from "./logic";
import { useClipboard } from "./state";

/** Where files go: a folder, or the root of a space. */
export interface Target {
  folder?: string;
  workspace?: string;
}

type Asked = { ask: ArrangeFiles; taken: ArrangedFiles["taken"]; done?: (now: ArrangedFiles) => void };

const idsOf = (items: Item[]) => ({
  files: items.flatMap((i) => (i.file ? [i.id] : [])),
  folders: items.flatMap((i) => (i.folder ? [i.id] : [])),
});

const SAID = {
  move: "moved",
  copy: "copied",
  trash: "trashed",
  restore: "restored",
  delete: "deleted",
} as const;

/**
 * What is done to several files and folders at once, with what is asked before: which one to keep when a name is taken,
 * and whether to delete for good. `asking` is the window that asks.
 */
export function useArranging() {
  const t = useTranslations("files.explorer");
  const notify = useNotify();
  const change = useArrangeFiles();
  const before = useBeforeDeleting();
  const clear = useClipboard((s) => s.clear);
  const [asked, setAsked] = useState<Asked | null>(null);

  const start = (ask: ArrangeFiles, done?: (now: ArrangedFiles) => void) =>
    change.mutate(ask, {
      onError: notify.error,
      onSuccess: (now) => {
        if (now.taken.length > 0) return setAsked({ ask, taken: now.taken, done });
        setAsked(null);
        if (now.failed.length > 0) notify.warn(t("notCopied", { names: now.failed.join(", ") }));
        if (now.done > 0) notify.saved(t(SAID[ask.action], { count: now.done }));
        // Cut files are in one place only: once there, there is nothing left to paste.
        if (ask.action === "move") clear();
        done?.(now);
      },
    });

  const to = (
    action: "move" | "copy",
    items: Item[],
    target: Target,
    done?: (now: ArrangedFiles) => void,
  ) => {
    if (items.length === 0) return;
    start(
      { action, ...idsOf(items), folder_id: target.folder ?? null, workspace_id: target.workspace ?? null },
      done,
    );
  };

  const asking: ReactNode = (
    <FormModal opened={asked !== null} onClose={() => setAsked(null)} title={t("taken.title")} size="md">
      {asked && (
        <div className="flex flex-col gap-4 text-sm">
          <p className="m-0">{t("taken.what", { count: asked.taken.length })}</p>
          <ul className="m-0 flex max-h-48 list-disc flex-col gap-1 overflow-y-auto ps-5">
            {asked.taken.map((n) => (
              <li key={`${n.folder}${n.name}`} className="break-words">
                {n.name}
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap justify-end gap-2">
            {(["skip", "replace", "keep_both"] as const).map((when) => (
              <Explained key={when} info={t(`taken.about.${when}`)}>
                <Button
                  variant={when === "keep_both" ? "filled" : "default"}
                  loading={change.isPending && change.variables?.when_taken === when}
                  onClick={() => start({ ...asked.ask, when_taken: when }, asked.done)}
                >
                  {t(`taken.${when}`)}
                </Button>
              </Explained>
            ))}
          </div>
        </div>
      )}
    </FormModal>
  );

  return {
    busy: change.isPending,
    asking,
    move: (items: Item[], target: Target, done?: (now: ArrangedFiles) => void) =>
      to("move", items, target, done),
    copy: (items: Item[], target: Target, done?: (now: ArrangedFiles) => void) =>
      to("copy", items, target, done),
    trash: (items: Item[]) => items.length > 0 && start({ action: "trash", ...idsOf(items) }),
    restore: (items: Item[]) => items.length > 0 && start({ action: "restore", ...idsOf(items) }),
    /** For good, from the trash or without going through it. */
    forever: async (items: Item[]) => {
      const [first] = items;
      if (!first) return;
      const question =
        items.length === 1 ? t("foreverOne", { name: first.name }) : t("forever", { count: items.length });
      const message =
        items.length === 1 && first.file ? await before(question, { file: first.id }) : question;
      if (!(await confirmAction({ message, confirmLabel: t("foreverDo") }))) return;
      const inTrash = (i: Item) => !!(i.file ?? i.folder)?.deleted_at;
      const gone = () => start({ action: "delete", ...idsOf(items) });
      if (items.every(inTrash)) return gone();
      change.mutate({ action: "trash", ...idsOf(items) }, { onError: notify.error, onSuccess: gone });
    },
  };
}

export type Arranging = ReturnType<typeof useArranging>;
