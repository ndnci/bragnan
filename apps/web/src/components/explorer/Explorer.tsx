"use client";

import { ActionIcon, Anchor, Button, FileButton, Menu, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import {
  IconArrowLeft,
  IconArrowRight,
  IconArrowUp,
  IconClipboard,
  IconCopy,
  IconCopyPlus,
  IconDownload,
  IconEye,
  IconFilePlus,
  IconFolderPlus,
  IconFolders,
  IconFolderSymlink,
  IconLayoutGrid,
  IconLayoutList,
  IconLayoutSidebar,
  IconList,
  IconPencil,
  IconPlus,
  IconRefresh,
  IconRestore,
  IconScissors,
  IconSearch,
  IconSelectAll,
  IconSortAscending,
  IconStar,
  IconStarOff,
  IconTrash,
  IconTrashX,
  IconUpload,
  IconX,
  type Icon,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import {
  fileContentUrl,
  fileKeys,
  useFiles,
  useFolders,
  useSetFileFavorite,
  useSetFolderFavorite,
  type FileEntry,
  type FileQuery,
  type Folder,
} from "@/lib/api";
import type { Act } from "@/lib/rightClick";
import { useThing } from "@/lib/thing";
import { Explained } from "../Explain";
import { FormModal } from "../FormModal";
import { MenuChoice } from "../MenuChoice";
import { formatBytes } from "../panels/files/format";
import { Empty, ListSkeleton, useNotify } from "../panels/ui";
import { NewFile, NewFolder } from "./forms";
import { Cell, GRID, Heading } from "./Items";
import {
  NOTHING,
  SORTS,
  choosable,
  hiddenIn,
  insideOne,
  itemsOf,
  only,
  shown,
  stepTo,
  stillThere,
  toggled,
  typed,
  upTo,
  type Chosen,
  type Item,
  type Sort,
  type View,
  type What,
} from "./logic";
import { MoveTo } from "./MoveTo";
import { Side, itemOfFolder, type Place } from "./Side";
import { changeLook, useClipboard, useLook } from "./state";
import { UploadList, useUploads } from "./uploads";
import { useArranging } from "./useArranging";
import { useDrops } from "./useDrops";
import { useRubberBand } from "./useRubberBand";

export type { Place } from "./Side";

const VIEW_ICONS: Record<View, Icon> = { icons: IconLayoutGrid, list: IconLayoutList, details: IconList };
/** Letters typed closer than this are one word to look for. */
const TYPING_MS = 900;
const SIGN = { size: 16, stroke: 1.7, "aria-hidden": true } as const;

const isMac = () => /Mac|iPhone|iPad/.test(navigator.platform);
/** A shortcut as this computer writes it. */
const shortcut = (key: string, ctrl = true) => (ctrl ? (isMac() ? `⌘${key}` : `Ctrl+${key}`) : key);

/** Something is chosen with the explorer, for another screen (ADR-0300): nothing is moved, renamed nor deleted meanwhile. */
export interface Picking {
  what: What;
  /** The files that suit, when only some do. */
  fits?: (file: FileEntry) => boolean;
  /** The kinds of files the window of the computer offers. */
  accept?: string;
  /** Whether a file of this computer can be sent from here. @default true */
  sends?: boolean;
  /** Folders that are moved: they are not a place for themselves. */
  not?: ReadonlySet<string>;
  /** At the bottom: what to do with those that are chosen now, or with the folder that is open. */
  foot: (now: { picked: Item[]; folder?: { id?: string; name: string } }) => ReactNode;
  /** One that was opened with two presses, or with Enter: it is the choice. */
  onPick: (items: Item[]) => void;
}

export interface ExplorerProps {
  picking?: Picking;
  workspace?: string;
  /** Its root, when there is more than one space. */
  rootName?: string;
  place: Place;
  onPlace: (place: Place) => void;
  onFile: (id: string, edit?: boolean) => void;
  /** The sorting rules, where the explorer is a whole screen. */
  sorting?: { open: boolean; waiting: number };
  onSorting?: () => void;
  /** The drive that is open. */
  drive?: string;
  /** What takes the place of the files: a drive, the sorting rules. */
  children?: ReactNode;
  /** In the trash: the button that empties it. */
  trashAction?: (empty: boolean) => ReactNode;
}

/**
 * Files as in the explorer of a computer (ADR-0276): places and folders at the side, three ways to show them, several chosen at
 * once, dragged, cut, copied and pasted, with the keyboard and the right-click of a computer. The screen of Files and the widget of
 * a page are both this one.
 */
export function Explorer(p: ExplorerProps) {
  const { workspace, place, onPlace, onFile, picking } = p;
  const t = useTranslations("files");
  const te = useTranslations("files.explorer");
  const tr = useTranslations("rightClick");
  const tips = useTranslations("tips");
  const locale = useLocale();
  const notify = useNotify();
  const qc = useQueryClient();
  const look = useLook();
  const touch = useMediaQuery("(pointer: coarse)", false, { getInitialValueInEffect: false }) ?? false;
  const list = useRef<HTMLDivElement>(null);
  const ids = useId();
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 250);
  const [chosenNow, setChosen] = useState<Chosen>(NOTHING);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [form, setForm] = useState<"folder" | "file" | null>(null);
  const [going, setGoing] = useState<{ how: "move" | "copy"; items: Item[] } | null>(null);
  const [sideOpen, setSideOpen] = useState(false);

  const several = !picking || picking.what === "files";
  const sends = !picking || (picking.what !== "folder" && picking.sends !== false);
  const inFolder = place.view === "all" && !q;
  const where: FileQuery = q
    ? { q }
    : place.view === "all"
      ? { folder_id: place.folder }
      : { [place.view]: true };
  const query = { ...where, ...(workspace && { workspace_id: workspace }) };
  const listed = useFiles(query);
  const folders = useFolders(workspace);
  const listing = listed.data;
  const space = workspace ?? listing?.workspace_id;
  const here = { folder: inFolder ? place.folder : undefined, workspace: space };
  const inTrash = place.view === "trash" && !q;

  const all = useMemo(() => (listing ? itemsOf(listing.folders, listing.files) : []), [listing]);
  const items = useMemo(
    // The latest first is what "recent" is: the order of the server stays.
    () =>
      place.view === "recent" && !q
        ? all.filter((i) => look.hidden || !i.name.startsWith("."))
        : shown(all, look, locale),
    [all, look, locale, place.view, q],
  );
  const order = useMemo(() => items.map((i) => i.key), [items]);
  const chosen = stillThere(chosenNow, order);
  const picked = items.filter((i) => chosen.keys.has(i.key));
  /** A folder can always be opened; whether it is what one looks for is another thing. */
  const suits = (i: Item) => !picking || choosable(i, picking.what, picking.fits);
  const isOff = (i: Item) =>
    i.folder ? !!picking?.not && insideOne(i.id, picking.not, folders.data ?? []) : !suits(i);

  const arranging = useArranging();
  const uploads = useUploads();
  const taken = useClipboard();
  // What was cut or copied is not for a window that only chooses.
  const clipboard = picking ? { ...taken, taken: null } : taken;
  const favoriteFile = useSetFileFavorite();
  const favoriteFolder = useSetFolderFavorite();
  const drops = useDrops({
    folders: folders.data ?? [],
    move: (moved, to) => arranging.move(moved, to),
    copy: (copied, to) => arranging.copy(copied, to),
    trash: (gone) => arranging.trash(gone),
    upload: (files, to) => void send(files, to),
  });
  /** Sends files of this computer. Where one is chosen, the one that arrives is the choice. */
  const send = async (files: File[], to: { folder?: string; workspace?: string }) => {
    if (!sends) return;
    const sent = await uploads.start(files, to);
    if (!picking || to.folder !== here.folder) return;
    const keys = itemsOf([], sent).flatMap((i) => (suits(i) ? [i.key] : []));
    const last = keys.at(-1);
    if (last)
      setChosen((now) =>
        picking.what === "file" ? only(last) : { keys: new Set([...now.keys, ...keys]), at: last },
      );
  };
  const leave = (to: Place) => {
    setSearch("");
    setChosen(NOTHING);
    setRenaming(null);
    setSideOpen(false);
    onPlace(to);
  };
  const trail = useTrail(place, leave);
  const open = (item: Item) => {
    if (inTrash) return;
    if (isOff(item)) return;
    if (item.folder) leave({ view: "all", folder: item.id });
    else if (picking) picking.onPick([item]);
    else onFile(item.id);
  };
  const up =
    inFolder && place.folder ? () => leave({ view: "all", folder: listing?.path.at(-1)?.id }) : undefined;

  /** What was moved or copied here is chosen once it is there, as on a computer. */
  const paste = (to = here) => {
    const taken = clipboard.taken;
    if (!taken) return;
    arranging[taken.how](taken.items, to, (now) =>
      setChosen({ keys: new Set([...now.folders.map((i) => `d${i}`), ...now.files.map((i) => `f${i}`)]) }),
    );
  };
  const favorite = (some: Item[], on: boolean) => {
    for (const i of some)
      (i.folder ? favoriteFolder : favoriteFile).mutate(
        { id: i.id, favorite: on },
        { onError: notify.error },
      );
  };
  const download = (some: Item[]) => {
    for (const i of some) {
      if (!i.file || i.file.scan_status === "infected") continue;
      const link = document.createElement("a");
      link.href = fileContentUrl(i.id, { download: true });
      link.download = i.name;
      link.click();
    }
  };

  /** Chosen for another screen, one is enough, and what does not suit stays out. */
  const choose = (now: Chosen) => {
    if (!picking) return setChosen(now);
    const keys = [...now.keys].filter((key) => items.some((i) => i.key === key && !isOff(i)));
    setChosen({ ...now, keys: new Set(several ? keys : keys.slice(-1)) });
  };

  /** Everything that can be done with these files and folders, for the right-click and for the bar above. */
  const actsOf = (some: Item[]): Act[] => {
    const [one] = some;
    if (!one || (picking && (some.length > 1 || !one.folder || isOff(one)))) return [];
    const locked = some.every((i) => i.canEdit) ? undefined : te("readOnly");
    const act = (id: string, label: string, Sign: Icon, run: () => void, more: Partial<Act> = {}): Act => ({
      id,
      label,
      sign: <Sign {...SIGN} />,
      run,
      ...more,
    });
    if (picking) return [act("open", tr("open"), IconEye, () => open(one), { keys: te("keys.enter") })];
    if (inTrash)
      return [
        act("restore", t("restore"), IconRestore, () => arranging.restore(some), { off: locked }),
        act("forever", t("deleteForever"), IconTrashX, () => void arranging.forever(some), {
          off: locked,
          danger: true,
          keys: shortcut(te("keys.delete"), false),
        }),
      ];
    const files = some.filter((i) => i.file && i.file.scan_status !== "infected");
    const favorites = some.every((i) => i.favorite);
    const single = some.length === 1;
    return [
      ...(single ? [act("open", tr("open"), IconEye, () => open(one), { keys: te("keys.enter") })] : []),
      act("cut", te("cut"), IconScissors, () => clipboard.take("move", some), {
        off: locked,
        keys: shortcut("X"),
        line: true,
      }),
      act("copy", te("copy"), IconCopy, () => clipboard.take("copy", some), { keys: shortcut("C") }),
      ...(single && one.folder && clipboard.taken
        ? [
            act("into", te("pasteInto"), IconClipboard, () => paste({ folder: one.id, workspace: space }), {
              off: locked,
            }),
          ]
        : []),
      act("duplicate", tr("duplicate"), IconCopyPlus, () => arranging.copy(some, placeOf(one, space)), {
        off: locked,
      }),
      act("moveTo", te("moveTo"), IconFolderSymlink, () => setGoing({ how: "move", items: some }), {
        off: locked,
      }),
      act("copyTo", te("copyTo"), IconFolders, () => setGoing({ how: "copy", items: some })),
      ...(single
        ? [
            act("rename", t("rename"), IconPencil, () => setRenaming(one.key), {
              off: locked,
              keys: "F2",
              line: true,
            }),
          ]
        : []),
      act(
        "favorite",
        t(favorites ? "unfavorite" : "favorite"),
        favorites ? IconStarOff : IconStar,
        () => favorite(some, !favorites),
        { line: !single },
      ),
      ...(files.length > 0 ? [act("download", t("download"), IconDownload, () => download(files))] : []),
      act("trash", t("trash"), IconTrash, () => arranging.trash(some), {
        off: locked,
        danger: true,
        keys: shortcut(te("keys.delete"), false),
      }),
    ];
  };

  const newActs: Act[] = inFolder
    ? [
        {
          id: "folder",
          label: t("newFolder"),
          sign: <IconFolderPlus {...SIGN} />,
          run: () => setForm("folder"),
        },
        ...(picking
          ? []
          : [
              {
                id: "file",
                label: t("editor.newFile"),
                sign: <IconFilePlus {...SIGN} />,
                run: () => setForm("file"),
              },
            ]),
      ]
    : [];
  /** What an empty place of the list offers. */
  const actsHere = (): Act[] => [
    ...newActs,
    ...(inFolder && clipboard.taken
      ? [
          {
            id: "paste",
            label: te("paste", { count: clipboard.taken.items.length }),
            sign: <IconClipboard {...SIGN} />,
            keys: shortcut("V"),
            run: () => paste(),
            line: true,
          },
        ]
      : []),
    ...(order.length > 0 && several
      ? [
          {
            id: "all",
            label: te("chooseAll"),
            sign: <IconSelectAll {...SIGN} />,
            keys: shortcut("A"),
            run: () => choose({ ...chosen, keys: new Set(order) }),
          },
        ]
      : []),
    {
      id: "view",
      label: te("show"),
      sign: <IconLayoutGrid {...SIGN} />,
      line: true,
      acts: (["icons", "list", "details"] as const).map((view) => ({
        id: view,
        label: te(`looks.${view}`),
        sign: iconOf(VIEW_ICONS[view]),
        on: look.view === view,
        run: () => changeLook({ view }),
      })),
    },
    {
      id: "sort",
      label: te("sortBy"),
      sign: <IconSortAscending {...SIGN} />,
      acts: [
        ...SORTS.map((sort) => ({
          id: sort,
          label: te(`sorts.${sort}`),
          on: look.sort === sort,
          run: () => changeLook({ sort }),
        })),
        {
          id: "down",
          label: te("backwards"),
          on: look.down,
          line: true,
          run: () => changeLook({ down: !look.down }),
        },
      ],
    },
    {
      id: "hidden",
      label: te("hiddenFiles"),
      on: look.hidden,
      run: () => changeLook({ hidden: !look.hidden }),
    },
    {
      id: "reload",
      label: tr("reload"),
      sign: <IconRefresh {...SIGN} />,
      line: true,
      run: () => void qc.invalidateQueries({ queryKey: fileKeys.all }),
    },
  ];
  const placeRef = useThing(actsHere);

  const letters = useRef({ said: "", at: 0 });
  const onKey = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing || (e.target as Element).closest("input, textarea")) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const go = (key: string | undefined) => {
      if (!key) return;
      choose(e.shiftKey && several ? upTo(chosen, key, order) : only(key));
      document.getElementById(`${ids}${key}`)?.scrollIntoView({ block: "nearest" });
    };
    const did = (() => {
      if (ctrl && !e.altKey) {
        const key = e.key.toLowerCase();
        if (key === "a" && several) return choose({ ...chosen, keys: new Set(order) });
        if (picking) return "no";
        if (key === "c" && picked.length && !inTrash) return clipboard.take("copy", picked);
        if (key === "x" && picked.length && !inTrash && picked.every((i) => i.canEdit))
          return clipboard.take("move", picked);
        if (key === "v" && inFolder) return paste();
        // The way of a Mac, whose keyboards often have no other key to delete.
        if (isMac() && key === "backspace" && picked.length && picked.every((i) => i.canEdit) && !inTrash)
          return arranging.trash(picked);
        return "no";
      }
      if (e.altKey) {
        if (e.key === "ArrowUp" && up) return up();
        if (e.key === "ArrowLeft" && trail.back) return trail.back();
        if (e.key === "ArrowRight" && trail.forward) return trail.forward();
        return "no";
      }
      if (e.key.startsWith("Arrow") || e.key === "Home" || e.key === "End") {
        const rtl = document.documentElement.dir === "rtl";
        const key =
          rtl && e.key === "ArrowLeft" ? "ArrowRight" : rtl && e.key === "ArrowRight" ? "ArrowLeft" : e.key;
        return go(stepTo(order, chosen.at, key, across(list.current)));
      }
      const [one] = picked;
      if (e.key === "Enter" && picked.length === 1 && one) return open(one);
      if (e.key === " " && chosen.at) return choose(toggled(chosen, chosen.at));
      if (e.key === "Backspace" && up) return up();
      if (e.key === "F2" && !picking && picked.length === 1 && one?.canEdit && !inTrash)
        return setRenaming(one.key);
      if (e.key === "Delete" && !picking && picked.length && picked.every((i) => i.canEdit)) {
        if (inTrash || e.shiftKey) return void arranging.forever(picked);
        return arranging.trash(picked);
      }
      if (e.key === "Escape") {
        if (picked.length > 0) return setChosen(NOTHING);
        if (clipboard.taken) return clipboard.clear();
        return "no";
      }
      if (e.key.length === 1 && e.key !== " ") {
        const now = Date.now();
        const said = now - letters.current.at < TYPING_MS ? letters.current.said + e.key : e.key;
        letters.current = { said, at: now };
        return go(typed(items, chosen.at, said, locale));
      }
      return "no";
    })();
    if (did === "no") return;
    e.preventDefault();
    // Escape empties the choice first; the screen closes with the next one.
    e.stopPropagation();
  };

  const band = useRubberBand(list, (keys, add) =>
    choose({ keys: new Set(add ? [...chosen.keys, ...keys] : keys), at: keys.at(-1) }),
  );

  const isEmpty = listing && items.length === 0;
  const hidden = look.hidden ? 0 : hiddenIn(all);
  const bytes = picked.reduce((sum, i) => sum + (i.file?.size ?? 0), 0);
  const bar = picked.length > 0 && !picking ? actsOf(picked) : [];
  const title = q
    ? t("results", { q })
    : place.view !== "all"
      ? t(`views.${place.view}`)
      : (listing?.folder?.name ?? p.rootName ?? t("root"));
  const side = (
    <Side
      workspace={workspace}
      place={p.children ? null : place}
      drive={p.drive}
      sorting={p.sorting}
      drops={drops}
      onPlace={leave}
      picking={picking && ((file) => choosable({ file }, picking.what, picking.fits))}
      onFile={(file) => {
        if (!picking) return onFile(file.id);
        picking.onPick(itemsOf([], [file]));
      }}
      onSorting={
        p.onSorting &&
        (() => {
          setSideOpen(false);
          p.onSorting?.();
        })
      }
      folderActs={(d: Folder) => actsOf([itemOfFolder(d)]).filter((a) => a.id !== "rename")}
    />
  );
  const drop = drops.on(here);

  return (
    <div className="@container flex min-h-0 flex-1 flex-col" data-testid="explorer">
      <div className="flex min-h-0 flex-1 gap-4">
        {look.side && (
          <div className="hidden w-52 shrink-0 overflow-y-auto border-e border-line pe-3 @3xl:block">
            {side}
          </div>
        )}
        <div className="flex min-w-0 flex-1 flex-col gap-3">
          <div className="flex flex-wrap items-center gap-1.5">
            <Tooltip label={te(look.side ? "hideSide" : "showSide")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                className="hidden @3xl:inline-flex"
                aria-label={te(look.side ? "hideSide" : "showSide")}
                aria-pressed={look.side}
                onClick={() => changeLook({ side: !look.side })}
              >
                <IconLayoutSidebar size={18} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={te("side")}>
              <ActionIcon
                variant={sideOpen ? "light" : "subtle"}
                color="gray"
                className="@3xl:hidden"
                aria-label={te("side")}
                aria-expanded={sideOpen}
                onClick={() => setSideOpen(!sideOpen)}
              >
                <IconLayoutSidebar size={18} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
            {!p.children && (
              <>
                <Go label={tr("back")} icon={IconArrowLeft} run={trail.back} flips />
                <Go label={te("forward")} icon={IconArrowRight} run={trail.forward} flips />
                <Go label={te("up")} icon={IconArrowUp} run={up} />
                <Path
                  title={title}
                  root={p.rootName ?? t("root")}
                  path={inFolder ? (listing?.path ?? []) : []}
                  folder={inFolder ? (listing?.folder ?? undefined) : undefined}
                  drops={drops}
                  workspace={space}
                  onOpen={(folder) => leave({ view: "all", folder })}
                />
                <TextInput
                  className="w-full @xl:w-56"
                  size="xs"
                  value={search}
                  onChange={(e) => setSearch(e.currentTarget.value)}
                  data-mantine-stop-propagation={search ? "true" : undefined}
                  onKeyDown={(e) => {
                    if (e.key !== "Escape" || !search) return;
                    e.stopPropagation();
                    setSearch("");
                  }}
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
              </>
            )}
          </div>
          {sideOpen && (
            <div className="max-h-[60dvh] overflow-y-auto rounded-xl border border-line bg-surface p-3 @3xl:hidden">
              {side}
            </div>
          )}
          {p.children ?? (
            <>
              <div className="flex min-h-8 flex-wrap items-center gap-1.5">
                {bar.length > 0 ? (
                  <Bar acts={bar} count={picked.length} onClear={() => setChosen(NOTHING)} />
                ) : (
                  <>
                    {inFolder && <New acts={newActs} />}
                    {inFolder && sends && (
                      <FileButton
                        multiple
                        accept={picking?.accept}
                        onChange={(files) => void send(files, here)}
                      >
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
                    )}
                    {inTrash && p.trashAction?.(all.length === 0)}
                    {inFolder && clipboard.taken && (
                      <Explained info={tips("filesPaste")}>
                        <Button
                          size="compact-sm"
                          variant="light"
                          color="accent"
                          loading={arranging.busy}
                          leftSection={<IconClipboard size={14} aria-hidden="true" />}
                          onClick={() => paste()}
                        >
                          {te("paste", { count: clipboard.taken.items.length })}
                        </Button>
                      </Explained>
                    )}
                    <Looks />
                  </>
                )}
              </div>
              <UploadList />
              <div
                ref={placeRef}
                className={`flex flex-1 flex-col rounded-xl ${picking ? "min-h-24 overflow-y-auto" : "min-h-56"} ${drop.over ? "outline-2 outline-dashed outline-accent" : ""}`}
                {...(inFolder && sends ? drop.props : {})}
                data-thing={title}
              >
                {!listing ? (
                  <ListSkeleton />
                ) : (
                  <>
                    {look.view === "details" && items.length > 0 && (
                      <Heading
                        look={look}
                        onSort={(sort: Sort) =>
                          changeLook({ sort, down: look.sort === sort ? !look.down : false })
                        }
                      />
                    )}
                    <div
                      ref={list}
                      role="listbox"
                      aria-multiselectable={several}
                      aria-label={t("title")}
                      aria-activedescendant={chosen.at ? `${ids}${chosen.at}` : undefined}
                      tabIndex={0}
                      // The window hears Escape before this list, and leaves it when the list has something to do with it.
                      data-mantine-stop-propagation={
                        picked.length > 0 || clipboard.taken ? "true" : undefined
                      }
                      className={`group/list relative flex-1 content-start p-1 outline-none ${isEmpty ? "" : GRID[look.view]}`}
                      onKeyDown={onKey}
                      onClick={(e) => e.target === e.currentTarget && !band.drawn() && setChosen(NOTHING)}
                      onPointerDown={band.start}
                    >
                      {isEmpty && (
                        <Empty>
                          {hidden > 0
                            ? te("onlyHidden", { count: hidden })
                            : inFolder && !sends
                              ? te("holds", { count: 0 })
                              : t(
                                  q
                                    ? "noMatch"
                                    : inTrash
                                      ? "emptyTrash"
                                      : place.view === "favorites"
                                        ? "emptyFavorites"
                                        : place.view === "recent"
                                          ? "explorer.noRecent"
                                          : "empty",
                                )}
                        </Empty>
                      )}
                      {items.map((item) => {
                        const isChosen = chosen.keys.has(item.key);
                        const into = item.folder
                          ? drops.on({ folder: item.id, workspace: space }, () => open(item))
                          : undefined;
                        return (
                          <Cell
                            key={item.key}
                            item={item}
                            look={look}
                            id={`${ids}${item.key}`}
                            chosen={isChosen}
                            at={chosen.at === item.key}
                            cut={
                              clipboard.taken?.how === "move" &&
                              clipboard.taken.items.some((i) => i.key === item.key)
                            }
                            over={!!into?.over}
                            renaming={renaming === item.key}
                            touch={touch}
                            off={isOff(item) ? te("unfit") : undefined}
                            // Several are chosen for another screen with a box: not everybody knows Ctrl.
                            boxed={picking ? several && suits(item) : undefined}
                            where={
                              inFolder ? undefined : placeName(item, folders.data, p.rootName ?? t("root"))
                            }
                            // A right-click on something that is not chosen is about it alone.
                            acts={() => actsOf(isChosen ? picked : [item])}
                            called={
                              isChosen && picked.length > 1
                                ? te("chosen", { count: picked.length })
                                : item.name
                            }
                            onRenamed={() => {
                              setRenaming(null);
                              list.current?.focus();
                            }}
                            onPress={(e) => {
                              if (renaming === item.key) return;
                              if (isOff(item)) return;
                              if (picking) {
                                if (touch && item.folder) return open(item);
                                if (several && (touch || e.ctrlKey || e.metaKey))
                                  return choose(toggled(chosen, item.key));
                                return choose(
                                  several && e.shiftKey ? upTo(chosen, item.key, order) : only(item.key),
                                );
                              }
                              // A finger opens, as everywhere on a phone; once something is chosen, it chooses.
                              if (touch && chosen.keys.size === 0) return open(item);
                              if (touch || e.ctrlKey || e.metaKey) setChosen(toggled(chosen, item.key));
                              else setChosen(e.shiftKey ? upTo(chosen, item.key, order) : only(item.key));
                            }}
                            onOpen={() => open(item)}
                            onTick={() => choose(toggled(chosen, item.key))}
                            drag={touch || inTrash || picking ? undefined : dragOf(item)}
                            drop={inTrash ? undefined : into?.props}
                          />
                        );
                      })}
                      {band.box}
                    </div>
                  </>
                )}
              </div>
              <div
                className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-line pt-2 text-xs text-muted"
                role="status"
              >
                <span>{te("count", { count: items.length })}</span>
                {picked.length > 0 && (
                  <span>
                    {te("chosen", { count: picked.length })}
                    {bytes > 0 && ` · ${formatBytes(bytes)}`}
                  </span>
                )}
                {hidden > 0 && !isEmpty && <span>{te("notShown", { count: hidden })}</span>}
                {!touch && picked.length === 0 && items.length > 0 && !inTrash && (
                  <span>{picking ? te(`howToChoose.${picking.what}`) : te("howToOpen")}</span>
                )}
              </div>
              {picking?.foot({
                picked: picked.filter(suits),
                folder: inFolder ? { id: place.folder, name: title } : undefined,
              })}
            </>
          )}
        </div>
      </div>
      <FormModal opened={form === "folder"} onClose={() => setForm(null)} title={t("newFolder")} size="md">
        <NewFolder
          folder={here.folder}
          workspace={space}
          onDone={() => setForm(null)}
          // Made while a folder is chosen, it is the one that was missing.
          onMade={(id) => picking?.what === "folder" && leave({ view: "all", folder: id })}
        />
      </FormModal>
      <FormModal opened={form === "file"} onClose={() => setForm(null)} title={t("editor.newFile")} size="md">
        <NewFile
          folder={here.folder}
          workspace={space}
          onCancel={() => setForm(null)}
          onMade={(id) => {
            setForm(null);
            onFile(id, true);
          }}
        />
      </FormModal>
      <MoveTo
        going={going}
        workspace={space}
        onClose={() => setGoing(null)}
        onGo={(how, some, to) => {
          setGoing(null);
          arranging[how](some, to);
        }}
      />
      {arranging.asking}
    </div>
  );

  /** Dragging one of those chosen takes them all; another one goes alone. */
  function dragOf(item: Item) {
    const together = chosen.keys.has(item.key) ? picked : [item];
    return drops.from(together);
  }
}

const iconOf = (Sign: Icon) => <Sign {...SIGN} />;

/** The folder something is in: a copy beside it goes there, wherever it was found. */
const placeOf = (item: Item, workspace?: string) => ({
  folder: (item.folder ? item.folder.parent_id : item.file.folder_id) ?? undefined,
  workspace,
});

function placeName(item: Item, folders: Folder[] | undefined, root: string): string | undefined {
  const id = placeOf(item).folder;
  return id ? folders?.find((f) => f.id === id)?.name : root;
}

/** How many things are in a line now, read from the screen: as many as start at the height of the first. */
function across(list: HTMLElement | null): number {
  const cells = [...(list?.querySelectorAll<HTMLElement>(":scope > [role=option]") ?? [])];
  const top = cells[0]?.offsetTop;
  const other = cells.findIndex((c) => c.offsetTop !== top);
  return other < 0 ? Math.max(cells.length, 1) : other;
}

const keyOf = (p: Place) => `${p.view}/${p.folder ?? ""}`;

/** The places seen here, to go back to and forward again. */
function useTrail(place: Place, go: (to: Place) => void) {
  const now = keyOf(place);
  const [trail, setTrail] = useState({ seen: [place], at: 0, last: now });
  const { seen, at } = trail;
  if (trail.last !== now) {
    // Another place than the one gone back to is a new step, and what was ahead is forgotten.
    const known = seen[at] !== undefined && keyOf(seen[at]) === now;
    setTrail(
      known ? { ...trail, last: now } : { seen: [...seen.slice(0, at + 1), place], at: at + 1, last: now },
    );
  }
  const to = (n: number) => {
    const there = seen[n];
    if (!there) return undefined;
    return () => {
      setTrail({ ...trail, at: n });
      go(there);
    };
  };
  return { back: to(at - 1), forward: to(at + 1) };
}

function Go({
  label,
  icon: Sign,
  run,
  flips,
}: {
  label: string;
  icon: Icon;
  run?: () => void;
  flips?: boolean;
}) {
  return (
    <Tooltip label={label}>
      <ActionIcon
        variant="subtle"
        color="gray"
        aria-label={label}
        data-disabled={!run || undefined}
        aria-disabled={!run}
        data-no-act
        onClick={() => run?.()}
      >
        <Sign size={18} aria-hidden="true" className={flips ? "rtl:-scale-x-100" : undefined} />
      </ActionIcon>
    </Tooltip>
  );
}

/** Where we are, folder after folder: each one opens, and takes what is dropped on it. */
function Path({
  title,
  root,
  path,
  folder,
  drops,
  workspace,
  onOpen,
}: {
  title: string;
  root: string;
  path: { id: string; name: string }[];
  folder?: { name: string };
  drops: ReturnType<typeof useDrops>;
  workspace?: string;
  onOpen: (folder?: string) => void;
}) {
  const t = useTranslations("files");
  const crumbs = folder ? [{ id: undefined, name: root }, ...path] : [];
  return (
    <nav
      aria-label={t("path")}
      className="flex min-w-0 flex-1 basis-40 flex-wrap items-center gap-x-1 text-sm"
    >
      {crumbs.map((c) => {
        const drop = drops.on({ folder: c.id, workspace });
        return (
          <span
            key={c.id ?? ""}
            className={`flex min-w-0 items-center gap-1 rounded-md ${drop.over ? "bg-[var(--accent)]/25" : ""}`}
            {...drop.props}
          >
            <Anchor
              component="button"
              type="button"
              size="sm"
              className="max-w-40 truncate"
              onClick={() => onOpen(c.id)}
            >
              {c.name}
            </Anchor>
            <span aria-hidden="true" className="text-muted">
              ›
            </span>
          </span>
        );
      })}
      <h3 className="m-0 min-w-0 truncate text-[15px] font-semibold">{title}</h3>
    </nav>
  );
}

function New({ acts }: { acts: Act[] }) {
  const te = useTranslations("files.explorer");
  return (
    <Menu position="bottom-start" withinPortal>
      <Menu.Target>
        <Button size="compact-sm" variant="default" leftSection={<IconPlus size={14} aria-hidden="true" />}>
          {te("new")}
        </Button>
      </Menu.Target>
      <Menu.Dropdown>
        {acts.map((a) => (
          <Menu.Item key={a.id} leftSection={a.sign} onClick={a.run}>
            {a.label}
          </Menu.Item>
        ))}
      </Menu.Dropdown>
    </Menu>
  );
}

/** How files are shown, on this device. */
function Looks() {
  const te = useTranslations("files.explorer");
  const look = useLook();
  const Now = VIEW_ICONS[look.view];
  return (
    <Menu position="bottom-end" withinPortal closeOnItemClick={false} width={230}>
      <Menu.Target>
        <Button
          size="compact-sm"
          variant="subtle"
          color="gray"
          className="ms-auto"
          leftSection={<Now size={14} aria-hidden="true" />}
        >
          {te("show")}
        </Button>
      </Menu.Target>
      <Menu.Dropdown>
        {(["icons", "list", "details"] as const).map((view) => (
          <MenuChoice
            key={view}
            one
            on={look.view === view}
            leftSection={iconOf(VIEW_ICONS[view])}
            onClick={() => changeLook({ view })}
          >
            {te(`looks.${view}`)}
          </MenuChoice>
        ))}
        <Menu.Divider />
        <Menu.Label>{te("sortBy")}</Menu.Label>
        {SORTS.map((sort) => (
          <MenuChoice key={sort} one on={look.sort === sort} onClick={() => changeLook({ sort })}>
            {te(`sorts.${sort}`)}
          </MenuChoice>
        ))}
        <MenuChoice on={look.down} onClick={() => changeLook({ down: !look.down })}>
          {te("backwards")}
        </MenuChoice>
        <Menu.Divider />
        <MenuChoice on={look.hidden} onClick={() => changeLook({ hidden: !look.hidden })}>
          {te("hiddenFiles")}
          <small className="block text-[11px] whitespace-normal text-muted">{te("hiddenFilesAbout")}</small>
        </MenuChoice>
      </Menu.Dropdown>
    </Menu>
  );
}

/** What can be done with what is chosen, above it: the same as the right-click, for who does not know it. */
function Bar({ acts, count, onClear }: { acts: Act[]; count: number; onClear: () => void }) {
  const te = useTranslations("files.explorer");
  return (
    <>
      <Tooltip label={te("chooseNone")}>
        <ActionIcon variant="subtle" color="gray" aria-label={te("chooseNone")} data-no-act onClick={onClear}>
          <IconX size={16} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      <span className="me-1 text-sm">{te("chosen", { count })}</span>
      {acts.map((a) => (
        <Tooltip key={a.id} label={a.off ? `${a.label}. ${a.off}` : a.label}>
          <ActionIcon
            variant="subtle"
            color={a.danger ? "red" : "gray"}
            aria-label={a.label}
            aria-disabled={a.off !== undefined}
            data-disabled={a.off !== undefined || undefined}
            onClick={() => a.off === undefined && a.run?.()}
          >
            {a.sign}
          </ActionIcon>
        </Tooltip>
      ))}
    </>
  );
}
