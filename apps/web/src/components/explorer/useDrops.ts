"use client";

import { useState, type DragEvent } from "react";
import { insideOne, type Item } from "./logic";
import { dragged } from "./state";
import type { Target } from "./useArranging";
import type { Folder } from "@/lib/api";

/** What a drag of ours says it is; one from the computer says "Files". */
const OURS = "application/x-bragnan-files";
/** Held this long over a folder, it opens. */
const OPENS_MS = 900;

const nameOf = (to: Target | "trash") => (to === "trash" ? to : `${to.workspace ?? ""}/${to.folder ?? ""}`);

/**
 * Files dragged from the explorer to a folder, the trash or a place of the side, and files of the computer dropped on them.
 * Ctrl (⌥ on a Mac) copies instead of moving, as in the explorers of computers.
 */
export function useDrops({
  folders,
  move,
  copy,
  trash,
  upload,
}: {
  folders: Folder[];
  move: (items: Item[], to: Target) => void;
  copy: (items: Item[], to: Target) => void;
  trash: (items: Item[]) => void;
  upload: (files: File[], to: Target) => void;
}) {
  const [over, setOver] = useState<string | null>(null);

  const fits = (e: DragEvent, to: Target | "trash") => {
    if (e.dataTransfer.types.includes(OURS)) {
      const moved = new Set(dragged.items.flatMap((i) => (i.folder ? [i.id] : [])));
      return to === "trash" || !insideOne(to.folder, moved, folders);
    }
    return to !== "trash" && e.dataTransfer.types.includes("Files");
  };

  return {
    /** What makes something that is dragged: these files and folders. */
    from: (items: Item[]) => ({
      onDragStart: (e: DragEvent) => {
        dragged.items = items;
        e.dataTransfer.setData(OURS, "");
        e.dataTransfer.effectAllowed = "copyMove";
        // On the desk of the computer, or in another program: the file itself, where the browser can.
        const [one] = items;
        if (items.length === 1 && one?.file) {
          const url = new URL(`/api/v1/files/${one.id}/content?download=true`, window.location.origin).href;
          e.dataTransfer.setData("DownloadURL", `${one.file.mime}:${one.name.replaceAll(":", "_")}:${url}`);
        }
      },
      onDragEnd: () => {
        dragged.items = [];
        setOver(null);
      },
    }),
    /** What takes what is dropped on it. `opens`: what happens when something is held over it for a while. */
    on: (to: Target | "trash", opens?: () => void) => {
      const name = nameOf(to);
      return {
        over: over === name,
        props: {
          onDragEnter: (e: DragEvent) => {
            if (!opens || !fits(e, to)) return;
            const where = e.currentTarget;
            window.setTimeout(() => where.matches("[data-over]") && opens(), OPENS_MS);
          },
          onDragOver: (e: DragEvent) => {
            if (!fits(e, to)) return;
            e.preventDefault();
            e.stopPropagation();
            const ours = e.dataTransfer.types.includes(OURS);
            e.dataTransfer.dropEffect =
              !ours || (to !== "trash" && (e.ctrlKey || e.altKey)) ? "copy" : "move";
            if (over !== name) setOver(name);
          },
          onDragLeave: (e: DragEvent) => {
            // Going over what is inside it is not leaving it.
            if (e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget)) return;
            setOver((now) => (now === name ? null : now));
          },
          onDrop: (e: DragEvent) => {
            if (!fits(e, to)) return;
            e.preventDefault();
            e.stopPropagation();
            setOver(null);
            if (!e.dataTransfer.types.includes(OURS)) {
              const files = [...e.dataTransfer.files];
              if (files.length > 0 && to !== "trash") upload(files, to);
              return;
            }
            const { items } = dragged;
            if (to === "trash") return trash(items);
            if (e.ctrlKey || e.altKey) return copy(items, to);
            // Dropped where it already is: nothing to do.
            const elsewhere = items.filter(
              (i) => ((i.folder ? i.folder.parent_id : i.file.folder_id) ?? undefined) !== to.folder,
            );
            if (elsewhere.length > 0) move(elsewhere, to);
          },
          "data-over": over === name || undefined,
        },
      };
    },
  };
}

export type Drops = ReturnType<typeof useDrops>;
