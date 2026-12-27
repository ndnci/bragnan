"use client";

import { isNote, noteKey, noteName } from "@bragnan/client/notes";
import { Button } from "@mantine/core";
import { IconFilePlus } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import type { NoteNames } from "@/components/answer/notes";
import { confirmAction } from "@/components/Confirm";
import { fileKeys, followNote, uploadFile, useNoteLinks, type FileEntry } from "@/lib/api";
import { useOffered } from "@/lib/access";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { FileIcon } from "./Rows";

/** Whether the names between double brackets of this file are links here. */
export function useIsNote(f: FileEntry): boolean {
  return useOffered("linked_notes") && isNote(f.mime) && f.scan_status !== "infected";
}

/** Where the names of a note lead, and what happens when one is pressed. */
export function useNoteNames(f: FileEntry): NoteNames | null {
  const t = useTranslations("files.linked");
  const on = useIsNote(f);
  const links = useNoteLinks(f.id, on);
  const go = useUi((s) => s.go);
  const notify = useNotify();
  const qc = useQueryClient();
  const known = useMemo(
    () => new Map(links.data?.names.map((n) => [n.key, n.file?.id ?? null] as const)),
    [links.data],
  );
  return useMemo(() => {
    if (!on) return null;
    const open = (file: string, edit?: true) => go({ panel: "files", file, edit });
    const write = async (name: string) => {
      const yes = await confirmAction({
        title: t("createTitle", { name: noteName(name) }),
        message: t("createText"),
        confirmLabel: t("create"),
        danger: false,
      });
      if (!yes) return;
      // A name with an ending of its own (a PDF, a table) is not one to write as a note.
      const file = /\.(md|markdown)$/i.test(name) ? name : `${name}.md`;
      const made = await uploadFile(new Blob([`# ${noteName(name)}\n\n`]), {
        name: file,
        folder_id: f.folder_id ?? undefined,
        workspace_id: f.workspace_id,
      });
      await qc.invalidateQueries({ queryKey: fileKeys.all });
      open(made.id, true);
    };
    return {
      at: (name) => known.get(noteKey(name)),
      follow: (name) => {
        const id = known.get(noteKey(name));
        if (id) return open(id);
        // Not in what was saved, or somebody wrote it since: the server knows.
        void followNote(f.id, name)
          .then((to) => (to ? open(to.id) : f.can_edit ? write(name) : notify.warn(t("missing"))))
          .catch(notify.error);
      },
    };
  }, [on, known, f.id, f.folder_id, f.workspace_id, f.can_edit, go, notify, qc, t]);
}

/** What a note names, and the notes that name it. */
export function LinkedNotes({ file: f, names }: { file: FileEntry; names: NoteNames }) {
  const t = useTranslations("files.linked");
  const links = useNoteLinks(f.id, true);
  const openFile = useUi((s) => s.openFile);
  const ago = useRelativeTime();
  const row =
    "flex w-full cursor-pointer items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-start text-sm hover:border-accent";
  return (
    <Card id="file-linked" title={t("title")} intro={t("intro")}>
      {!links.data ? (
        <ListSkeleton />
      ) : (
        <div className="grid gap-4 sm:grid-cols-2">
          <section className="flex min-w-0 flex-col gap-2" aria-labelledby="file-linked-from">
            <h4 id="file-linked-from" className="m-0 text-xs font-semibold text-muted">
              {t("from")}
            </h4>
            {links.data.from.length === 0 ? (
              <Empty>{t("fromNone")}</Empty>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-2 p-0">
                {links.data.from.map((n) => (
                  <li key={n.id}>
                    <button type="button" className={row} onClick={() => openFile(n.id)}>
                      <FileIcon mime={f.mime} />
                      <span className="min-w-0 flex-1 truncate" dir="auto">
                        {noteName(n.name)}
                      </span>
                      <span className="shrink-0 text-xs text-muted">{ago(n.updated_at)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
          <section className="flex min-w-0 flex-col gap-2" aria-labelledby="file-linked-names">
            <h4 id="file-linked-names" className="m-0 text-xs font-semibold text-muted">
              {t("names")}
            </h4>
            {links.data.names.length === 0 ? (
              <Empty>{t("namesNone")}</Empty>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-2 p-0">
                {links.data.names.map((n) =>
                  n.file ? (
                    <li key={n.key}>
                      <button type="button" className={row} onClick={() => openFile(n.file!.id)}>
                        <FileIcon mime={f.mime} />
                        <span className="min-w-0 flex-1 truncate" dir="auto">
                          {noteName(n.file.name)}
                        </span>
                        <span className="shrink-0 text-xs text-muted">{ago(n.file.updated_at)}</span>
                      </button>
                    </li>
                  ) : (
                    <li
                      key={n.key}
                      className="flex items-center gap-2 rounded-xl border border-dashed border-line px-3 py-1.5 text-sm"
                    >
                      <span className="min-w-0 flex-1 truncate text-muted" dir="auto">
                        {noteName(n.name)}
                      </span>
                      {f.can_edit ? (
                        <Button
                          size="compact-xs"
                          variant="default"
                          className="shrink-0"
                          leftSection={<IconFilePlus size={13} aria-hidden="true" />}
                          aria-label={t("createNamed", { name: noteName(n.name) })}
                          onClick={() => names.follow(n.name)}
                        >
                          {t("create")}
                        </Button>
                      ) : (
                        <span className="shrink-0 text-xs text-muted">{t("missing")}</span>
                      )}
                    </li>
                  ),
                )}
              </ul>
            )}
          </section>
        </div>
      )}
    </Card>
  );
}
