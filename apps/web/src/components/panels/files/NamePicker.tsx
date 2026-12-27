"use client";

import { chosenName, noteName, writingName } from "@bragnan/client/notes";
import { Portal } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect, useId, useLayoutEffect, useState, type RefObject } from "react";
import { filesQuery, type FileEntry } from "@/lib/api";
import { placeOnScreen, typeIn, type Offered } from "./CodeArea";
import { FileIcon } from "./Rows";

/** Names offered at once. */
const MOST = 8;

/**
 * The files whose name begins to be written after `[[`, under the cursor (ADR-0218). The cursor stays in the text: arrows
 * choose, Enter or Tab writes the name, Escape leaves it as it is.
 */
export function NamePicker({
  file: f,
  area,
  text,
  at,
  onChange,
  onOffered,
}: {
  file: FileEntry;
  area: RefObject<HTMLTextAreaElement | null>;
  text: string;
  /** Where the cursor is. */
  at: number;
  onChange: (text: string) => void;
  onOffered: (offered: Offered | null) => void;
}) {
  const t = useTranslations("files.linked");
  const list = useId();
  const writing = writingName(text, at);
  // Left with Escape: this name is no longer offered anything.
  const [left, setLeft] = useState<number | null>(null);
  const on = writing !== null && writing.from !== left;
  const [q] = useDebouncedValue(writing?.words.trim() ?? "", 150);
  const found = useQuery({
    // Without a letter yet, those beside this one.
    ...filesQuery(
      q
        ? { q, workspace_id: f.workspace_id }
        : { folder_id: f.folder_id ?? undefined, workspace_id: f.workspace_id },
    ),
    enabled: on,
    placeholderData: keepPreviousData,
  });
  const files = on ? (found.data?.files ?? []).filter((x) => x.id !== f.id).slice(0, MOST) : [];
  const [picked, setPicked] = useState(0);
  const [asked, setAsked] = useState(q);
  if (asked !== q) {
    setAsked(q);
    setPicked(0);
  }
  const current = Math.min(picked, files.length - 1);
  const open = files.length > 0;
  const active = open ? `${list}-${current}` : undefined;

  useEffect(() => {
    onOffered(active ? { list, active } : null);
  }, [active, list, onOffered]);

  // Under the line being written, or above it when there is no room.
  const from = writing?.from;
  const [box, setBox] = useState<{ top?: number; bottom?: number; left: number } | null>(null);
  useLayoutEffect(() => {
    const field = area.current;
    if (!open || from === undefined || !field) return;
    const place = () => {
      const there = placeOnScreen(field, from);
      if (!there) return;
      const left = Math.max(8, Math.min(there.left, window.innerWidth - 296));
      setBox(
        there.bottom + 300 < window.innerHeight
          ? { top: there.bottom + 4, left }
          : { bottom: window.innerHeight - there.top + 4, left },
      );
    };
    place();
    window.addEventListener("scroll", place, true);
    window.addEventListener("resize", place);
    return () => {
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
    };
  }, [area, open, from, text]);

  const choose = (name: string) => {
    const field = area.current;
    const change = field && chosenName(field.value, field.selectionStart, name);
    if (!field || !change) return;
    // After the brackets, whether they were there or not.
    const end = change.from + change.insert.length;
    const after = field.value.startsWith("]]", change.to) ? end + 2 : end;
    typeIn(field, { ...change, select: [after, after] }, onChange);
  };

  useEffect(() => {
    const field = area.current;
    if (!field || !open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
      const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
      if (step) setPicked((current + step + files.length) % files.length);
      else if ((e.key === "Enter" || e.key === "Tab") && !e.shiftKey) choose(files[current]!.name);
      else if (e.key === "Escape") setLeft(from ?? null);
      else return;
      // The field and the window have their own use of these keys.
      e.preventDefault();
      e.stopPropagation();
    };
    field.addEventListener("keydown", onKey);
    return () => field.removeEventListener("keydown", onKey);
  });

  if (!open || !box) return null;
  return (
    <Portal>
      <ul
        id={list}
        role="listbox"
        aria-label={t("offered")}
        className="fixed z-[400] m-0 flex w-72 list-none flex-col rounded-xl border border-line bg-bg p-1 shadow-lg"
        style={box}
      >
        {files.map((x, i) => (
          <li
            key={x.id}
            id={`${list}-${i}`}
            role="option"
            aria-selected={i === current}
            className={`flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-sm ${
              i === current ? "bg-surface text-accent" : ""
            }`}
            onMouseEnter={() => setPicked(i)}
            // The cursor stays in the text.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => choose(x.name)}
          >
            <FileIcon mime={x.mime} size={16} />
            <span className="min-w-0 flex-1 truncate" dir="auto">
              {noteName(x.name)}
            </span>
          </li>
        ))}
      </ul>
    </Portal>
  );
}
