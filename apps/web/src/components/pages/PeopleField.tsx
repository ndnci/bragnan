"use client";

import {
  closestCenter,
  DndContext,
  MouseSensor,
  TouchSensor,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import { Combobox, Loader, PillsInput, useCombobox } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ITEM_WORDS, type TileConfig, type TileItem } from "@bragnan/client/pages";
import {
  chosenIn,
  isStranger,
  lineOf,
  looksOf,
  MOST_PEOPLE,
  peopleTyped,
  soughtIn,
  WHOLE_PAGE,
  withGroups,
  withMore,
  type PagePerson,
} from "@bragnan/client/turns";
import { usePagePeople } from "@/lib/pages";
import { Avatar } from "../Avatar";
import { MultiSelect } from "../Select";
import { PersonBadge } from "./PersonBadge";

/** How long a search waits for the rest of what is typed. */
const TYPING_MS = 250;
/** The choice of the list that takes what is typed as it is: somebody without an account. */
const AS_TYPED = "typed";

/** What the library would say aloud, in English: the menu of each badge does the same, in words of ours. */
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
 * Who takes turns (ADR-0308): everyone of the page or of a space, and people, one badge each, in their order. What is typed is a
 * name like any other; the list offers those who have an account, by page and by space, and an `@` looks for them alone.
 */
export function PeopleField({
  page,
  config,
  was,
  errors,
  onChange,
}: {
  page: string;
  config: TileConfig;
  /** As it was when the form was opened. */
  was: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.turns");
  const tl = useTranslations("pages.lines");
  const offered = usePagePeople(page);
  const [typed, setTyped] = useState("");
  /** Found by a search: the list of everyone may not have them. */
  const [picked, setPicked] = useState<PagePerson[]>([]);
  const input = useRef<HTMLInputElement>(null);
  const list = useCombobox({ onDropdownClose: () => list.resetSelectedOption() });
  const { said, account } = soughtIn(typed);
  const sought = account || said !== "";
  const [asked] = useDebouncedValue(said, TYPING_MS);
  const found = usePagePeople(page, asked, sought);
  const searching = sought && (asked !== said || found.isFetching);

  const groups = config.with ?? [];
  const people = config.items ?? [];
  const chosen = chosenIn(people);
  const brought = people.filter((p) => p.group);
  const change = (now: TileItem[], whole = groups) =>
    onChange({
      ...config,
      with: whole.length ? whole : undefined,
      items: withGroups(now, was.items ?? [], whole, offered.data),
    });
  const looks = looksOf(offered.data?.page, ...(offered.data?.spaces ?? []).map((s) => s.people), picked);
  const lookOf = (p: TileItem) => (p.user ? looks.get(p.user) : undefined);

  const sections = sought
    ? [{ id: WHOLE_PAGE, name: t("ofPage"), people: found.data?.page ?? [] }, ...(found.data?.spaces ?? [])]
        .map((s) => ({ ...s, people: s.people.filter((p) => !chosen.some((c) => c.user === p.user)) }))
        .filter((s) => s.people.length > 0)
    : [];
  const first = sections[0]?.people[0]?.user;
  const { selectFirstOption, resetSelectedOption } = list;
  useEffect(() => {
    // After an `@`, Enter takes the first one; a name that is typed stays what it is until somebody is chosen.
    if (account && first) selectFirstOption();
    else resetSelectedOption();
  }, [account, first, said, selectFirstOption, resetSelectedOption]);

  /** What is typed or pasted becomes badges; an `@` that names nobody stays in the field until it is left (`all`). */
  const take = (words: string, all = false) => {
    const { people: named, left } = peopleTyped(words, offered.data);
    const more = all && left ? [...named, { text: left }] : named;
    if (more.length) change(withMore(chosen, more));
    setTyped(all ? "" : left);
    return left;
  };
  const write = (now: string) => {
    // Several at once, or a keyboard that says no key.
    if (/[\n,;]/.test(now)) {
      if (!take(now)) list.closeDropdown();
      return;
    }
    setTyped(now);
    if (now.trim()) list.openDropdown();
    else list.closeDropdown();
  };
  const pick = (value: string) => {
    if (value === AS_TYPED) take(said);
    else {
      const user = value.slice(value.indexOf(":") + 1);
      const who = sections.flatMap((s) => s.people).find((p) => p.user === user);
      if (!who) return;
      setPicked([...picked, who]);
      change(withMore(chosen, [lineOf(who)]));
      setTyped("");
    }
    list.closeDropdown();
    input.current?.focus();
  };
  const move = (from: number, to: number) => {
    const now = [...chosen];
    now.splice(to, 0, ...now.splice(from, 1));
    change(now);
  };
  const sensors = useSensors(
    // A press that does not move opens the menu of the badge.
    useSensor(MouseSensor, { activationConstraint: { distance: 6 } }),
    useSensor(TouchSensor, { activationConstraint: { delay: 220, tolerance: 8 } }),
  );
  const stranger = people.find(isStranger);
  const wrong =
    people.length > MOST_PEOPLE
      ? tl("many", { max: MOST_PEOPLE })
      : people.some((p) => p.text.length > ITEM_WORDS)
        ? tl("long", { max: ITEM_WORDS })
        : stranger
          ? t("nobody", { name: stranger.text })
          : errors.items;
  return (
    <>
      <MultiSelect
        label={t("groups")}
        description={t("groupsAbout")}
        placeholder={groups.length ? undefined : t("noGroup")}
        disabled={offered.isPending}
        value={groups}
        error={errors.with}
        data={[
          { value: WHOLE_PAGE, label: t("everyonePage") },
          ...(offered.data?.spaces ?? []).map((s) => ({
            value: s.id,
            label: t("everyoneSpace", { space: s.name }),
          })),
        ]}
        onChange={(whole) => change(chosen, whole)}
      />
      {brought.length > 0 && (
        <div className="-mt-1.5 flex flex-wrap items-center gap-1.5" data-testid="brought">
          <span className="text-xs text-muted">{t("brought")}</span>
          {brought.map((p) => (
            <PersonBadge key={p.user} person={p} look={lookOf(p)} />
          ))}
        </div>
      )}
      <Combobox store={list} onOptionSubmit={pick} position="bottom-start" withinPortal>
        <Combobox.DropdownTarget>
          <PillsInput
            label={t("people")}
            description={t("peopleAbout")}
            error={wrong}
            onClick={() => input.current?.focus()}
          >
            <DndContext
              sensors={sensors}
              collisionDetection={closestCenter}
              accessibility={SILENT}
              onDragEnd={({ active, over }) => {
                if (over && over.id !== active.id) move(Number(active.id) - 1, Number(over.id) - 1);
              }}
            >
              <div className="flex min-h-[68px] flex-wrap content-start items-center gap-1.5 py-1">
                {chosen.map((p, i) => (
                  <Movable key={`${i}:${p.user ?? p.id ?? p.text}`} id={i + 1}>
                    <PersonBadge
                      person={p}
                      look={lookOf(p)}
                      onMove={{
                        earlier: i > 0 ? () => move(i, i - 1) : undefined,
                        later: i < chosen.length - 1 ? () => move(i, i + 1) : undefined,
                      }}
                      onRemove={() => change(chosen.filter((_, k) => k !== i))}
                    />
                  </Movable>
                ))}
                <Combobox.EventsTarget withExpandedAttribute withKeyboardNavigation={list.dropdownOpened}>
                  <PillsInput.Field
                    ref={input}
                    className="h-7 min-w-32 flex-1"
                    aria-label={t("people")}
                    placeholder={t("nameHint")}
                    value={typed}
                    onChange={(e) => write(e.currentTarget.value)}
                    onPaste={(e) => {
                      const pasted = e.clipboardData.getData("text");
                      if (!/[\n,;]/.test(pasted)) return;
                      e.preventDefault();
                      take(typed + pasted);
                    }}
                    onKeyDown={(e) => {
                      if (e.nativeEvent.isComposing) return;
                      if (e.key === "Backspace" && !typed && chosen.length) {
                        e.preventDefault();
                        change(chosen.slice(0, -1));
                      } else if (e.key === "Enter" && list.getSelectedOptionIndex() < 0) {
                        e.preventDefault();
                        if (!take(typed)) list.closeDropdown();
                      }
                    }}
                    onBlur={() => {
                      take(typed, true);
                      list.closeDropdown();
                    }}
                  />
                </Combobox.EventsTarget>
              </div>
            </DndContext>
          </PillsInput>
        </Combobox.DropdownTarget>
        <Combobox.Dropdown hidden={!sought}>
          <Combobox.Options mah={280} className="overflow-y-auto" aria-label={t("choose")}>
            {!account && said && (
              <Combobox.Option value={AS_TYPED}>
                <span className="flex items-center gap-2.5">
                  <span className="grid size-[26px] shrink-0 place-items-center rounded-full border border-dashed border-line text-muted">
                    <IconPlus size={14} aria-hidden="true" />
                  </span>
                  <span className="min-w-0">
                    <span className="block truncate" dir="auto">
                      {t("addName", { name: said })}
                    </span>
                    <span className="block text-xs text-muted">{t("addNameAbout")}</span>
                  </span>
                </span>
              </Combobox.Option>
            )}
            {sections.map((s) => (
              <Combobox.Group key={s.id} label={s.name}>
                {s.people.map((p) => (
                  <Combobox.Option key={p.user} value={`${s.id}:${p.user}`}>
                    <span className="flex items-center gap-2.5">
                      {/* On the chosen line too, whose colour is that of the initials. */}
                      <span className="grid rounded-full bg-[var(--surface-solid,var(--surface))]">
                        <Avatar name={p.name} avatar={p.avatar} size={26} />
                      </span>
                      <span className="min-w-0 truncate" dir="auto">
                        {p.name}
                      </span>
                    </span>
                  </Combobox.Option>
                ))}
              </Combobox.Group>
            ))}
            {sections.length === 0 && (searching || account) && (
              <Combobox.Empty>
                {searching ? <Loader size="xs" aria-label={t("searching")} /> : t("noneFound")}
              </Combobox.Empty>
            )}
          </Combobox.Options>
        </Combobox.Dropdown>
      </Combobox>
    </>
  );
}

/** A badge that is dragged to another place. */
function Movable({ id, children }: { id: number; children: ReactNode }) {
  const { setNodeRef: hold, listeners, transform, isDragging } = useDraggable({ id });
  const { setNodeRef: receive, isOver } = useDroppable({ id });
  return (
    <span
      ref={(node) => {
        hold(node);
        receive(node);
      }}
      {...listeners}
      className={`inline-flex max-w-full rounded-full ${isDragging ? "relative z-10 opacity-80" : isOver ? "outline-2 outline-offset-1 outline-accent" : ""}`}
      style={transform ? { transform: `translate(${transform.x}px, ${transform.y}px)` } : undefined}
    >
      {children}
    </span>
  );
}
