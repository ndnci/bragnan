"use client";

import { ActionIcon, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconArrowsSort,
  IconChevronDown,
  IconChevronRight,
  IconClock,
  IconCloudPlus,
  IconFolder,
  IconFolders,
  IconStar,
  IconTrash,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useMemo, useState, type ReactNode } from "react";
import { useDrives, useFiles, useFolders, type FileEntry, type Folder } from "@/lib/api";
import type { Act } from "@/lib/rightClick";
import { useUi } from "@/lib/store";
import { useThing } from "@/lib/thing";
import { FileIcon } from "../panels/files/Rows";
import { DriveIcon } from "../panels/DrivesSettings";
import type { Item } from "./logic";
import { changeLook, useLook } from "./state";
import type { Drops } from "./useDrops";

/** What the explorer shows: a folder (the root without one), or files gathered from everywhere. */
export interface Place {
  view: "all" | "recent" | "favorites" | "trash";
  folder?: string;
}

const PLACES: { view: Place["view"]; icon: Icon }[] = [
  { view: "all", icon: IconFolders },
  { view: "recent", icon: IconClock },
  { view: "favorites", icon: IconStar },
  { view: "trash", icon: IconTrash },
];

/** The left of the explorer: favorites, places, the tree of folders, and the drives. Each part folds. */
export function Side({
  workspace,
  place,
  drive,
  sorting,
  drops,
  onPlace,
  onFile,
  onSorting,
  folderActs,
  picking,
}: {
  /**
   * Something is chosen here for another screen, and whether a file suits: only the places where it can be, without the trash nor the
   * drives.
   */
  picking?: (file: FileEntry) => boolean;
  workspace?: string;
  place: Place | null;
  /** The drive that is open, instead of a place. */
  drive?: string;
  /** What is left out where the explorer is only a part of a screen. */
  sorting?: { open: boolean; waiting: number };
  drops: Drops;
  onPlace: (place: Place) => void;
  onFile: (file: FileEntry) => void;
  onSorting?: () => void;
  folderActs: (folder: Folder) => Act[];
}) {
  const t = useTranslations("files");
  const te = useTranslations("files.explorer");
  const favorites = useFiles({ favorites: true, ...(workspace && { workspace_id: workspace }) });
  const folders = useFolders(workspace);
  const drives = useDrives();
  const go = useUi((s) => s.go);
  const openSettings = useUi((s) => s.openSettings);
  const held = favorites.data && {
    folders: favorites.data.folders,
    files: picking ? favorites.data.files.filter(picking) : favorites.data.files,
  };

  return (
    <nav className="flex flex-col gap-3 text-sm" aria-label={te("side")}>
      {held && held.folders.length + held.files.length > 0 && (
        <Part id="favorites" title={t("views.favorites")}>
          <ul className="m-0 flex list-none flex-col p-0">
            {held.folders.map((d) => (
              <Line
                key={d.id}
                sign={<IconFolder size={16} className="text-accent" aria-hidden="true" />}
                label={d.name}
                on={place?.view === "all" && place.folder === d.id}
                drop={drops.on({ folder: d.id, workspace })}
                acts={() => folderActs(d)}
                onOpen={() => onPlace({ view: "all", folder: d.id })}
              />
            ))}
            {held.files.map((f) => (
              <Line
                key={f.id}
                sign={<FileIcon mime={f.mime} size={16} />}
                label={f.name}
                onOpen={() => onFile(f)}
              />
            ))}
          </ul>
        </Part>
      )}
      <Part id="places" title={te("places")}>
        <ul className="m-0 flex list-none flex-col p-0">
          {PLACES.filter(({ view }) => !picking || view !== "trash").map(({ view, icon: Sign }) => (
            <Line
              key={view}
              sign={<Sign size={16} aria-hidden="true" />}
              label={t(`views.${view}`)}
              on={place?.view === view && !place.folder}
              drop={
                view === "all" ? drops.on({ workspace }) : view === "trash" ? drops.on("trash") : undefined
              }
              onOpen={() => onPlace({ view })}
            />
          ))}
          {sorting && onSorting && (
            <Line
              sign={<IconArrowsSort size={16} aria-hidden="true" />}
              label={
                sorting.waiting > 0 ? t("views.sortingCount", { count: sorting.waiting }) : t("views.sorting")
              }
              on={sorting.open}
              onOpen={onSorting}
            />
          )}
        </ul>
      </Part>
      {folders.data && folders.data.length > 0 && (
        <Part id="tree" title={te("folders")}>
          <Tree
            folders={folders.data}
            open={place?.view === "all" ? place.folder : undefined}
            line={(d) => ({
              drop: drops.on({ folder: d.id, workspace }),
              acts: () => folderActs(d),
              onOpen: () => onPlace({ view: "all", folder: d.id }),
            })}
          />
        </Part>
      )}
      {!picking && (
        <Part id="drives" title={te("drives")}>
          <ul className="m-0 flex list-none flex-col p-0">
            {drives.data?.drives.map((d) => (
              <Line
                key={d.id}
                sign={<DriveIcon kind={d.kind} size={16} />}
                label={d.label}
                on={drive === d.id}
                onOpen={() => go({ panel: "files", drive: d.id })}
              />
            ))}
            <Line
              sign={<IconCloudPlus size={16} aria-hidden="true" />}
              label={drives.data?.drives.length ? t("sources.manage") : t("sources.connect")}
              hint={drives.data?.drives.length ? undefined : t("sources.none")}
              onOpen={() => openSettings("drives")}
            />
          </ul>
        </Part>
      )}
    </nav>
  );
}

/** A part of the side: its title folds it, and it stays so on this device. */
function Part({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  const { folded } = useLook();
  const list = useId();
  const open = !folded.includes(id);
  return (
    <section className="flex flex-col gap-0.5" aria-label={title}>
      <UnstyledButton
        className="flex items-center gap-1 rounded-md px-1 py-0.5 text-[11px] font-semibold tracking-wide text-muted hover:text-ink"
        aria-expanded={open}
        aria-controls={list}
        onClick={() => changeLook({ folded: open ? [...folded, id] : folded.filter((f) => f !== id) })}
      >
        <Arrow open={open} />
        {title}
      </UnstyledButton>
      <div id={list} hidden={!open}>
        {open && children}
      </div>
    </section>
  );
}

function Arrow({ open }: { open: boolean }) {
  const Sign = open ? IconChevronDown : IconChevronRight;
  return <Sign size={13} className="shrink-0" aria-hidden="true" />;
}

interface LineProps {
  sign: ReactNode;
  label: string;
  hint?: string;
  on?: boolean;
  drop?: ReturnType<Drops["on"]>;
  acts?: () => Act[];
  onOpen: () => void;
}

const none = (): Act[] => [];

function Line({
  depth = 0,
  before,
  under,
  ...p
}: LineProps & { depth?: number; before?: ReactNode; under?: ReactNode }) {
  const ref = useThing(p.acts ?? none);
  return (
    <li ref={ref}>
      <div
        className={`flex items-center rounded-lg ${
          p.drop?.over ? "bg-[var(--accent)]/25" : p.on ? "bg-[var(--accent)]/15" : "hover:bg-surface"
        }`}
        style={{ paddingInlineStart: depth * 12 }}
        {...p.drop?.props}
      >
        {before}
        <UnstyledButton
          data-open
          className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-start text-sm"
          aria-current={p.on || undefined}
          title={p.hint ?? p.label}
          onClick={p.onOpen}
        >
          <span className="grid w-4 shrink-0 place-items-center text-muted">{p.sign}</span>
          <span className="truncate">{p.label}</span>
        </UnstyledButton>
      </div>
      {under}
    </li>
  );
}

/** The folders inside each other. The one that is open is always in sight, whatever was folded. */
function Tree({
  folders,
  open,
  line,
}: {
  folders: Folder[];
  open?: string;
  line: (folder: Folder) => Pick<LineProps, "drop" | "acts" | "onOpen">;
}) {
  const t = useTranslations("files.explorer");
  const [pressed, setPressed] = useState<Record<string, boolean>>({});
  const { inside, above } = useMemo(() => {
    const inside = new Map<string, Folder[]>();
    const byId = new Map(folders.map((f) => [f.id, f]));
    for (const f of [...folders].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }))) {
      // A folder whose parent cannot be seen is at the top.
      const parent = f.parent_id && byId.has(f.parent_id) ? f.parent_id : "";
      inside.set(parent, [...(inside.get(parent) ?? []), f]);
    }
    const above = new Set<string>();
    let at = open ? byId.get(open)?.parent_id : null;
    while (at && !above.has(at)) {
      above.add(at);
      at = byId.get(at)?.parent_id;
    }
    return { inside, above };
  }, [folders, open]);

  const branch = (parent: string, depth: number): ReactNode => (
    <ul className="m-0 flex list-none flex-col p-0">
      {inside.get(parent)?.map((f) => {
        const more = inside.has(f.id);
        const unfolded = more && (pressed[f.id] ?? above.has(f.id));
        return (
          <Line
            key={f.id}
            depth={depth}
            sign={<IconFolder size={16} aria-hidden="true" />}
            label={f.name}
            on={open === f.id}
            before={
              more ? (
                <Tooltip label={t(unfolded ? "fold" : "unfold", { name: f.name })}>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    data-no-act
                    aria-expanded={unfolded}
                    aria-label={t(unfolded ? "fold" : "unfold", { name: f.name })}
                    onClick={() => setPressed((p) => ({ ...p, [f.id]: !unfolded }))}
                  >
                    <Arrow open={unfolded} />
                  </ActionIcon>
                </Tooltip>
              ) : (
                <span className="w-[18px] shrink-0" />
              )
            }
            under={unfolded && branch(f.id, depth + 1)}
            {...line(f)}
          />
        );
      })}
    </ul>
  );
  return branch("", 0);
}

/** The folder a line of the side is about, as something to act on. */
export const itemOfFolder = (folder: Folder): Item => ({
  key: `d${folder.id}`,
  id: folder.id,
  name: folder.name,
  modified: folder.updated_at,
  favorite: folder.favorite,
  canEdit: folder.can_edit,
  folder,
});
