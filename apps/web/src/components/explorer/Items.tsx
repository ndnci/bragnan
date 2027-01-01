"use client";

import { Checkbox, TextInput, UnstyledButton } from "@mantine/core";
import {
  IconArrowNarrowDown,
  IconArrowNarrowUp,
  IconFolderFilled,
  IconStarFilled,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useRef, useState, type DragEvent, type MouseEvent, type ReactNode } from "react";
import { fieldErrors } from "@/lib/errors";
import type { Act } from "@/lib/rightClick";
import { useThing } from "@/lib/thing";
import { useUpdateFile, useUpdateFolder } from "@/lib/api";
import { WordBadge } from "../Explain";
import { FileBadges, FileIcon } from "../panels/files/Rows";
import { formatBytes } from "../panels/files/format";
import { useNotify } from "../panels/ui";
import { nameEnd, type Item, type Look, type Sort, type View } from "./logic";

/** The columns of the details, the same in their heading and in each line. */
const COLUMNS =
  "grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 @2xl:grid-cols-[minmax(0,1fr)_9rem_6rem_7rem]";

export const GRID: Record<View, string> = {
  icons: "grid grid-cols-[repeat(auto-fill,minmax(7rem,1fr))] gap-1.5",
  list: "grid grid-cols-[repeat(auto-fill,minmax(13rem,1fr))] gap-x-2 gap-y-0.5",
  details: "flex flex-col gap-0.5",
};

const SMALL = new Set(["image/png", "image/jpeg", "image/webp"]);
/** What the server makes a small copy of (`MAX_UPLOAD_BYTES` in crates/files/src/picture.rs). */
const SMALL_BYTES = 10 * 1024 * 1024;

function Sign({ item, view }: { item: Item; view: View }) {
  const [broken, setBroken] = useState(false);
  const big = view === "icons";
  const f = item.file;
  if (item.folder)
    return <IconFolderFilled size={big ? 52 : 18} className="shrink-0 text-accent" aria-hidden="true" />;
  if (!f) return null;
  if (big && !broken && SMALL.has(f.mime) && f.size <= SMALL_BYTES && f.scan_status !== "infected")
    return (
      // eslint-disable-next-line @next/next/no-img-element -- a picture of the person, behind their session
      <img
        src={`/api/v1/files/${f.id}/picture?v=${f.current_version}`}
        alt=""
        loading="lazy"
        decoding="async"
        draggable={false}
        className="max-h-[52px] max-w-full rounded-md object-contain"
        onError={() => setBroken(true)}
      />
    );
  return (
    <span className="shrink-0 text-muted">
      <FileIcon mime={f.mime} size={big ? 44 : 18} />
    </span>
  );
}

/** The name, written again in its place. Enter keeps it, Escape gives it up. */
function Rename({ item, onDone }: { item: Item; onDone: () => void }) {
  const t = useTranslations("files");
  const tc = useTranslations();
  const notify = useNotify();
  const file = useUpdateFile();
  const folder = useUpdateFolder();
  const field = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(item.name);
  const [refused, setRefused] = useState<string>();
  const leaving = useRef(false);
  useEffect(() => {
    field.current?.focus();
    field.current?.setSelectionRange(0, nameEnd(item.name, !!item.folder));
  }, [item.name, item.folder]);
  const save = () => {
    const typed = name.trim();
    if (leaving.current) return;
    if (!typed || typed === item.name) return onDone();
    leaving.current = true;
    (item.folder ? folder : file).mutate(
      { id: item.id, name: typed },
      {
        onSuccess: onDone,
        onError: (e) => {
          leaving.current = false;
          const said = fieldErrors(e, tc).name;
          setRefused(said);
          if (!said) notify.error(e);
          field.current?.focus();
        },
      },
    );
  };
  return (
    <TextInput
      ref={field}
      size="xs"
      className="w-full min-w-0"
      aria-label={t(item.folder ? "folderName" : "fields.name")}
      value={name}
      error={refused}
      onChange={(e) => setName(e.currentTarget.value)}
      onBlur={save}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      data-mantine-stop-propagation="true" // Escape leaves the name, not the window.
      onKeyDown={(e) => {
        // The keys of the explorer are not for the one who writes a name.
        e.stopPropagation();
        if (e.key === "Enter") save();
        if (e.key === "Escape") {
          leaving.current = true;
          onDone();
        }
      }}
    />
  );
}

export interface CellProps {
  item: Item;
  look: Look;
  id: string;
  chosen: boolean;
  /** The one the keyboard is on. */
  at: boolean;
  cut: boolean;
  /** Something is held over this folder. */
  over: boolean;
  renaming: boolean;
  /** It cannot be chosen here: why, for a pointer over it. */
  off?: string;
  /** With a box to choose it, whatever the pointer. */
  boxed?: boolean;
  /** With a finger: a box to choose it, as pressing opens it. */
  touch: boolean;
  /** Where it is, when it is found outside its folder. */
  where?: string;
  acts: () => Act[];
  /** What its menu is about: its name, or how many are chosen with it. */
  called: string;
  onRenamed: () => void;
  onPress: (e: MouseEvent) => void;
  onOpen: () => void;
  onTick: () => void;
  drag?: {
    onDragStart: (e: DragEvent) => void;
    onDragEnd: () => void;
  };
  drop?: {
    onDragEnter: (e: DragEvent) => void;
    onDragOver: (e: DragEvent) => void;
    onDragLeave: (e: DragEvent) => void;
    onDrop: (e: DragEvent) => void;
  };
}

/** One file or folder, in one of the three views. */
export function Cell(p: CellProps) {
  const { item, look } = p;
  const t = useTranslations("files");
  const te = useTranslations("files.explorer");
  const format = useFormatter();
  const ref = useThing(p.acts);
  const { file } = item;
  const when = format.dateTime(new Date(item.modified), { dateStyle: "medium" });
  const size = file ? formatBytes(file.size) : te("holds", { count: item.folder?.items ?? 0 });
  const box = (p.boxed ?? p.touch) && (
    <Checkbox
      size="xs"
      tabIndex={-1}
      data-no-act
      checked={p.chosen}
      aria-label={te("choose", { name: item.name })}
      onChange={p.onTick}
      onClick={(e) => e.stopPropagation()}
    />
  );
  const name = p.renaming ? (
    <Rename item={item} onDone={p.onRenamed} />
  ) : (
    <span
      data-name
      title={p.off ? `${item.name}. ${p.off}` : item.name}
      className={
        look.view === "icons" ? "line-clamp-2 w-full text-center text-xs break-words" : "truncate text-sm"
      }
    >
      {item.name}
    </span>
  );
  const star = item.favorite && (
    <IconStarFilled size={12} className="shrink-0 text-yellow-500" aria-label={te("isFavorite")} />
  );
  const common = {
    ref,
    id: p.id,
    role: "option",
    "aria-selected": p.chosen,
    "aria-disabled": p.off !== undefined || undefined,
    "data-key": item.key,
    "data-thing": p.called,
    draggable: !!p.drag && !p.renaming,
    onClick: p.onPress,
    onDoubleClick: () => !p.renaming && !p.touch && p.onOpen(),
    ...p.drag,
    ...p.drop,
    className: [
      "relative min-w-0 cursor-default rounded-lg border select-none [content-visibility:auto]",
      p.over
        ? "border-accent bg-[var(--accent)]/25"
        : p.chosen
          ? "border-accent/60 bg-[var(--accent)]/15"
          : "border-transparent hover:bg-surface",
      p.at ? "group-focus-visible/list:outline-2 group-focus-visible/list:outline-accent" : "",
      p.off ? "opacity-40" : p.cut || item.name.startsWith(".") ? "opacity-60" : "",
    ].join(" "),
  } as const;

  if (look.view === "icons")
    return (
      <div
        {...common}
        className={`${common.className} flex h-[7.25rem] flex-col items-center gap-1.5 p-2 [contain-intrinsic-size:7.25rem]`}
      >
        <span className="grid h-[52px] w-full shrink-0 place-items-center">
          <Sign item={item} view="icons" />
        </span>
        {name}
        {box && <span className="absolute start-1.5 top-1.5">{box}</span>}
        <span className="absolute end-1.5 top-1.5 flex items-center gap-1">
          {star}
          {(file?.scan_status === "infected" || file?.scan_status === "pending") && (
            <FileBadges file={file} />
          )}
        </span>
      </div>
    );
  if (look.view === "list")
    return (
      <div
        {...common}
        className={`${common.className} flex h-9 items-center gap-2 px-2 [contain-intrinsic-size:2.25rem]`}
      >
        {box}
        <Sign item={item} view="list" />
        {name}
        {star}
      </div>
    );
  return (
    <div
      {...common}
      className={`${common.className} ${COLUMNS} min-h-10 px-2 py-1 [contain-intrinsic-size:auto_2.5rem]`}
    >
      <span className="flex min-w-0 items-center gap-2">
        {box}
        <Sign item={item} view="details" />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-1.5">
            {name}
            {star}
          </span>
          <Under item={item} where={p.where}>
            <span className="@2xl:hidden">
              {when} · {size}
            </span>
          </Under>
        </span>
      </span>
      <span className="hidden text-xs text-muted @2xl:block">{when}</span>
      <span className="hidden text-end text-xs text-muted tabular-nums @2xl:block">{size}</span>
      <span className="hidden truncate text-xs text-muted @2xl:block">
        {file ? typeOf(file.name) || t("explorer.kinds.file") : t("explorer.kinds.folder")}
      </span>
    </div>
  );
}

const typeOf = (name: string) => {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toUpperCase() : "";
};

/** Under the name, in the details: where it is, its tags, who made it, its versions. */
function Under({ item, where, children }: { item: Item; where?: string; children: ReactNode }) {
  const t = useTranslations("files");
  const f = item.file;
  return (
    <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted">
      {children}
      {where !== undefined && <span className="truncate">{where}</span>}
      {f && f.versions > 1 && <span>{t("versionsCount", { count: f.versions })}</span>}
      {f?.tags.map((tag) => (
        <WordBadge key={tag} size="xs" variant="outline" color="gray">
          {tag}
        </WordBadge>
      ))}
      {f && <FileBadges file={f} />}
    </span>
  );
}

/** The heading of the details: a press sorts by that column, a second one the other way round. */
export function Heading({ look, onSort }: { look: Look; onSort: (sort: Sort) => void }) {
  const t = useTranslations("files.explorer");
  const Way: Icon = look.down ? IconArrowNarrowDown : IconArrowNarrowUp;
  const column = (sort: Sort, className: string) => (
    <UnstyledButton
      className={`flex items-center gap-1 rounded-md py-1 text-xs text-muted hover:text-ink ${className}`}
      aria-label={t(look.sort === sort && !look.down ? "sortDown" : "sortUp", { by: t(`sorts.${sort}`) })}
      onClick={() => onSort(sort)}
    >
      {t(`sorts.${sort}`)}
      {look.sort === sort && <Way size={13} aria-hidden="true" />}
    </UnstyledButton>
  );
  return (
    <div className={`${COLUMNS} border-b border-line px-2`} data-no-act>
      {column("name", "")}
      {column("modified", "hidden @2xl:flex")}
      {column("size", "hidden justify-end @2xl:flex")}
      {column("type", "hidden @2xl:flex")}
    </div>
  );
}
