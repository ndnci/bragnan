"use client";

import {
  DndContext,
  DragOverlay,
  MouseSensor,
  pointerWithin,
  rectIntersection,
  TouchSensor,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
  type CollisionDetection,
} from "@dnd-kit/core";
import { ActionIcon, Menu, Tooltip } from "@mantine/core";
import { IconArrowsTransferDown } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState, type ReactNode } from "react";

/** A column of cards: the state of tasks, a choice of a table. */
export interface Lane<T> {
  id: string;
  name: string;
  /** The colour of its mark: a value of CSS. */
  color?: string;
  /** How many there are, when more than those shown. */
  count?: number;
  items: T[];
}

/** Under the pointer; between two columns, the one the card covers the most. */
const under: CollisionDetection = (args) => {
  const there = pointerWithin(args);
  return there.length > 0 ? there : rectIntersection(args);
};

/** What the library would say aloud, in English: the menu of each card does the same, in words of ours. */
const SILENT = {
  announcements: {
    onDragStart: () => undefined,
    onDragOver: () => undefined,
    onDragEnd: () => undefined,
    onDragCancel: () => undefined,
  },
  screenReaderInstructions: { draggable: "" },
};

/**
 * Cards in columns, moved from one to another by dragging them (after a long press with a finger, so that a list
 * still scrolls), or with the menu of each card, which the keyboard reaches.
 */
export function Lanes<T extends { id: string }>({
  lanes,
  nameOf,
  canMove,
  refuses,
  onMove,
  card,
  empty,
  foot,
  menu = true,
}: {
  lanes: Lane<T>[];
  nameOf: (item: T) => string;
  canMove: (item: T) => boolean;
  /** Why this card cannot go there. */
  refuses?: (item: T, lane: string) => string | null;
  onMove: (item: T, lane: string) => void;
  card: (item: T, lane: string) => ReactNode;
  empty: ReactNode;
  foot?: (lane: Lane<T>) => ReactNode;
  /** The card has other buttons that move it. */
  menu?: boolean;
}) {
  const [held, setHeld] = useState<{ item: T; from: string } | null>(null);
  const sensors = useSensors(
    // A press that does not move opens the card.
    useSensor(MouseSensor, { activationConstraint: { distance: 6 } }),
    useSensor(TouchSensor, { activationConstraint: { delay: 220, tolerance: 8 } }),
  );
  const find = (id: string) => {
    const from = lanes.find((l) => l.items.some((i) => i.id === id));
    const item = from?.items.find((i) => i.id === id);
    return from && item ? { item, from: from.id } : null;
  };
  // Three fit beside one another; more of them are looked at from side to side.
  const few = lanes.length <= 3;
  return (
    <DndContext
      sensors={sensors}
      collisionDetection={under}
      accessibility={SILENT}
      onDragStart={(e) => setHeld(find(String(e.active.id)))}
      onDragCancel={() => setHeld(null)}
      onDragEnd={(e) => {
        const to = e.over ? String(e.over.id) : null;
        const moved = held;
        setHeld(null);
        if (moved && to !== null && to !== moved.from && !refuses?.(moved.item, to)) onMove(moved.item, to);
      }}
    >
      <div
        className={
          few
            ? "grid grid-cols-1 gap-3 md:auto-cols-fr md:grid-flow-col"
            : "flex items-stretch gap-3 overflow-x-auto pb-2"
        }
      >
        {lanes.map((lane) => (
          <Column
            key={lane.id}
            lane={lane}
            few={few}
            held={held !== null && held.from !== lane.id}
            refused={held && held.from !== lane.id ? (refuses?.(held.item, lane.id) ?? null) : null}
            empty={empty}
            foot={foot?.(lane)}
          >
            {lane.items.map((item) => (
              <Held key={item.id} id={item.id} still={!canMove(item)}>
                {card(item, lane.id)}
                {menu && canMove(item) && (
                  <MoveMenu
                    name={nameOf(item)}
                    lanes={lanes.filter((l) => l.id !== lane.id)}
                    refuses={(to) => refuses?.(item, to) ?? null}
                    onMove={(to) => onMove(item, to)}
                  />
                )}
              </Held>
            ))}
          </Column>
        ))}
      </div>
      <DragOverlay dropAnimation={null}>
        {held && (
          <div
            aria-hidden="true"
            className="cursor-grabbing rounded-xl border border-[var(--accent)] bg-surface shadow-lg"
          >
            {card(held.item, held.from)}
          </div>
        )}
      </DragOverlay>
    </DndContext>
  );
}

function Column<T>({
  lane,
  few,
  held,
  refused,
  empty,
  foot,
  children,
}: {
  lane: Lane<T>;
  few: boolean;
  /** A card of another column is being moved. */
  held: boolean;
  refused: string | null;
  empty: ReactNode;
  foot?: ReactNode;
  children: ReactNode[];
}) {
  const id = useId();
  const { setNodeRef, isOver } = useDroppable({ id: lane.id });
  const over = held && isOver;
  return (
    <section
      ref={setNodeRef}
      className={`flex min-w-0 flex-col gap-2 rounded-2xl border bg-bg p-3 transition-colors ${
        few ? "" : "w-[min(78vw,270px)] shrink-0"
      } ${over && !refused ? "border-[var(--accent)] bg-[var(--accent)]/5" : "border-line"} ${
        over && refused ? "opacity-60" : ""
      }`}
      aria-labelledby={id}
    >
      <h3 id={id} className="m-0 flex items-center gap-2 text-[13px] font-semibold">
        {lane.color && (
          <span
            aria-hidden="true"
            className="h-2.5 w-2.5 shrink-0 rounded-full"
            style={{ background: lane.color }}
          />
        )}
        <span className="min-w-0 flex-1 truncate" dir="auto">
          {lane.name}
        </span>
        <span className="text-xs font-normal text-muted">{lane.count ?? lane.items.length}</span>
      </h3>
      {over && refused && <p className="m-0 text-xs text-muted">{refused}</p>}
      {children.length === 0 ? empty : <ul className="m-0 flex list-none flex-col gap-2 p-0">{children}</ul>}
      {foot && <div className="mt-auto">{foot}</div>}
    </section>
  );
}

function Held({ id, still, children }: { id: string; still: boolean; children: ReactNode }) {
  const { setNodeRef, listeners, isDragging } = useDraggable({ id, disabled: still });
  return (
    <li
      ref={setNodeRef}
      {...listeners}
      className={`relative rounded-xl bg-surface select-none [-webkit-touch-callout:none] ${
        still ? "" : "cursor-grab"
      } ${isDragging ? "opacity-40" : ""}`}
    >
      {children}
    </li>
  );
}

function MoveMenu({
  name,
  lanes,
  refuses,
  onMove,
}: {
  name: string;
  lanes: Pick<Lane<unknown>, "id" | "name" | "color">[];
  refuses: (lane: string) => string | null;
  onMove: (lane: string) => void;
}) {
  const t = useTranslations("lanes");
  return (
    <Menu position="bottom-end" withinPortal>
      <Tooltip label={t("move")}>
        <Menu.Target>
          <ActionIcon
            className="absolute! end-1.5 top-1.5"
            variant="subtle"
            color="gray"
            size="sm"
            aria-label={t("moveOne", { name })}
            data-does={t("move")}
          >
            <IconArrowsTransferDown size={14} aria-hidden="true" />
          </ActionIcon>
        </Menu.Target>
      </Tooltip>
      <Menu.Dropdown mah={320} style={{ overflowY: "auto" }}>
        <Menu.Label>{t("to")}</Menu.Label>
        {lanes.map((l) => {
          const why = refuses(l.id);
          return (
            <Menu.Item
              key={l.id}
              disabled={!!why}
              data-reason-shown={why ? true : undefined}
              leftSection={
                <span
                  aria-hidden="true"
                  className="block h-2.5 w-2.5 rounded-full"
                  style={{ background: l.color ?? "var(--muted)" }}
                />
              }
              onClick={() => onMove(l.id)}
            >
              <span dir="auto">{l.name}</span>
              {why && <span className="block text-[11px] text-muted">{why}</span>}
            </Menu.Item>
          );
        })}
      </Menu.Dropdown>
    </Menu>
  );
}
