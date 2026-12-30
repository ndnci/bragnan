"use client";

import {
  DndContext,
  DragOverlay,
  MouseSensor,
  pointerWithin,
  TouchSensor,
  useDroppable,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import { Button, Radio, SegmentedControl, TextInput } from "@mantine/core";
import {
  IconAlignJustified,
  IconArrowsHorizontal,
  IconArrowsMove,
  IconBoxAlignBottom,
  IconBoxAlignLeft,
  IconBoxAlignRight,
  IconCircle,
  IconCircleDot,
  IconCircleOff,
  IconEye,
  IconEyeOff,
  IconFileText,
  IconHandMove,
  IconHandOff,
  IconLayoutSidebar,
  IconLayoutSidebarRight,
  IconLetterCase,
  IconListDetails,
  IconMessage,
  IconMessages,
  IconMinus,
  IconMoon,
  IconRectangle,
  IconScript,
  IconSparkles,
  IconSquareRoundedChevronDown,
  IconTextDecrease,
  IconTextIncrease,
  IconViewportWide,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { accentOf } from "@bragnan/client/accents";
import {
  LAYOUTS,
  MADE,
  madeText,
  ownChoice,
  phoneMade,
  settingsOf,
  settled,
  type Made,
  type OwnLayout,
} from "@/lib/layouts";
import { useAccentChoice } from "@/lib/preferences";
import { AccentPicker } from "../AccentPicker";
import { Explained, SubmitButton } from "../Explain";
import { Notice } from "../Notice";
import { LayoutMiniature, placed, type Part } from "./LayoutMiniature";

/** The settings under the question they answer, in the order they are asked. */
const GROUPS = {
  places: ["list", "sphere", "answer", "box"],
  talk: ["flow", "fit", "steps", "greeting", "swipe"],
  reading: ["width", "text", "density"],
  look: ["sky", "colour"],
} as const;

const ICONS: Record<string, Record<string, Icon>> = {
  list: {
    beside: IconListDetails,
    left: IconLayoutSidebar,
    right: IconLayoutSidebarRight,
    button: IconSquareRoundedChevronDown,
  },
  sphere: { above: IconCircle, side: IconBoxAlignLeft, small: IconCircleDot, none: IconCircleOff },
  answer: { here: IconRectangle, side: IconBoxAlignRight },
  box: { bottom: IconBoxAlignBottom, middle: IconMinus },
  flow: { one: IconMessage, thread: IconMessages },
  fit: { scrolls: IconScript, whole: IconFileText },
  steps: { folded: IconEyeOff, open: IconListDetails },
  greeting: { shown: IconEye, hidden: IconEyeOff },
  swipe: { no: IconHandOff, yes: IconHandMove },
  width: {
    usual: IconRectangle,
    narrow: IconAlignJustified,
    wide: IconArrowsHorizontal,
    full: IconViewportWide,
  },
  text: { usual: IconLetterCase, small: IconTextDecrease, large: IconTextIncrease },
  density: { usual: IconAlignJustified, compact: IconMinus, airy: IconArrowsMove },
  sky: { live: IconSparkles, calm: IconMoon },
};

/** Where a part goes when it is dropped, in the frame of the miniature. */
const SLOTS: Record<Part, Record<string, number[]>> = {
  list: { left: [0.6, 1, 7, 38], beside: [8.2, 7, 9, 26], right: [56.4, 1, 7, 38] },
  sphere: { side: [9, 13, 12, 14], above: [25, 1, 14, 13], small: [40, 1, 9, 9] },
  answer: { here: [18, 13, 22, 18], side: [41.5, 3, 21.5, 34] },
  box: { middle: [18, 18, 28, 6], bottom: [18, 33, 28, 6] },
};
/** The value of those that leave the screen: the line under the miniature takes them. */
const AWAY: Partial<Record<Part, string>> = { list: "button", sphere: "none" };
/** Those that only show before anything is asked. */
const AT_REST = ["greeting", "box"];

/** What the library would say aloud, in English: the choices do the same, in words of ours. */
const SILENT = {
  announcements: {
    onDragStart: () => undefined,
    onDragOver: () => undefined,
    onDragEnd: () => undefined,
    onDragCancel: () => undefined,
  },
  screenReaderInstructions: { draggable: "" },
};

const spec = (id: string) => MADE.find((m) => m.id === id)!;

export interface Draft {
  /** The one that is changed; a new one without it. */
  id?: string;
  name: string;
  made: Made;
}

/**
 * Making an arrangement of the home screen (ADR-0259): every choice on one side, what it gives on the other, where
 * the parts are also dragged to their places. `named`: it is kept under a name, among the person's own.
 */
export function LayoutEditor({
  draft,
  phone,
  named = true,
  own,
  saving,
  error,
  onSave,
  onUse,
  onBack,
}: {
  draft: Draft;
  /** The screen it is looked at on first. */
  phone: boolean;
  named?: boolean;
  own: readonly OwnLayout[];
  saving: boolean;
  /** What the server says of the name. */
  error?: string;
  onSave: (draft: Draft) => void;
  /** Takes one that is there already. */
  onUse: (choice: string) => void;
  onBack: () => void;
}) {
  const t = useTranslations("settings.layout");
  const tm = useTranslations("settings.layout.make");
  const [name, setName] = useState(draft.name);
  const [made, setMade] = useState(() => settled(draft.made));
  const [small, setSmall] = useState(phone);
  const [rest, setRest] = useState(false);
  const [held, setHeld] = useState<Part | null>(null);
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 6 } }),
    useSensor(TouchSensor, { activationConstraint: { delay: 220, tolerance: 8 } }),
  );
  const mine = useAccentChoice().accent;

  const set = (id: string, value: string) => {
    setMade((was) => {
      const now: Record<string, string> = { ...was, [id]: value };
      // One thing at a time is beside the conversation, and it is a thread: the last one asked for wins.
      if ((id === "sphere" && value === "side") || (id === "flow" && value === "one")) now.answer = "here";
      return settled(now);
    });
    setRest(AT_REST.includes(id));
  };

  const text = madeText(made);
  const twin = own.find((l) => l.id !== draft.id && l.settings === text);
  const listed = twin ? undefined : LAYOUTS.find((l) => madeText(settingsOf(l)) === text);
  const same = twin?.name ?? (listed && t(`names.${listed.id}`));
  const unchanged = draft.id !== undefined && name.trim() === draft.name && madeText(draft.made) === text;
  const nameless = named && !name.trim();

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!same && !unchanged && !nameless) onSave({ id: draft.id, name: name.trim(), made });
  };
  const reason = same ? tm("same", { name: same }) : tm(unchanged ? "unchanged" : "nameFirst");

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={pointerWithin}
      accessibility={SILENT}
      onDragStart={(e) => setHeld(e.active.id as Part)}
      onDragCancel={() => setHeld(null)}
      onDragEnd={(e) => {
        setHeld(null);
        const [part, value] = String(e.over?.id ?? "").split(":");
        if (part && value && part === e.active.id) set(part, value);
      }}
    >
      <form className="flex flex-col gap-4" onSubmit={submit} data-testid="layout-editor">
        <div className="layout-make">
          <div className="flex min-w-0 flex-col gap-5">
            {named && (
              <TextInput
                label={tm("name")}
                placeholder={tm("namePlaceholder")}
                maxLength={60}
                required
                value={name}
                error={error}
                onChange={(e) => setName(e.currentTarget.value)}
              />
            )}
            {(Object.keys(GROUPS) as (keyof typeof GROUPS)[]).map((group) => (
              <section key={group} className="flex flex-col gap-4">
                <h3 className="m-0 border-b border-line pb-1.5 text-sm font-semibold">
                  {tm(`groups.${group}`)}
                </h3>
                {GROUPS[group].map((id) =>
                  id === "colour" ? (
                    <Colour key={id} value={made.colour!} mine={mine.id} onChange={(v) => set("colour", v)} />
                  ) : (
                    <Setting
                      key={id}
                      id={id}
                      value={made[id]!}
                      // A thread shows whole answers: there is nothing to choose.
                      idle={
                        id === "fit" && made.flow === "thread" && made.answer === "here"
                          ? tm("wholeInThread")
                          : undefined
                      }
                      onChange={(v) => set(id, v)}
                    />
                  ),
                )}
              </section>
            ))}
          </div>
          <div className="layout-make-shown flex min-w-0 flex-col gap-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <SegmentedControl
                size="xs"
                aria-label={t("screens.label")}
                value={small ? "phone" : "wide"}
                onChange={(v) => setSmall(v === "phone")}
                data={[
                  { value: "wide", label: t("screens.wide") },
                  { value: "phone", label: t("screens.phone") },
                ]}
              />
              <SegmentedControl
                size="xs"
                aria-label={tm("moments.label")}
                value={rest ? "rest" : "talk"}
                onChange={(v) => setRest(v === "rest")}
                data={[
                  { value: "talk", label: tm("moments.talk") },
                  { value: "rest", label: tm("moments.rest") },
                ]}
              />
            </div>
            <LayoutMiniature made={small ? phoneMade(made) : made} phone={small} rest={rest} movable={!small}>
              {held &&
                Object.entries(SLOTS[held]).map(([value, at]) => (
                  <Slot key={value} id={`${held}:${value}`} at={at} label={tm(`values.${held}.${value}`)} />
                ))}
            </LayoutMiniature>
            {!small && (
              <Away
                held={held}
                away={(Object.keys(AWAY) as Part[]).filter((part) => made[part] === AWAY[part])}
                onBack={(part) => set(part, spec(part).values[0]!)}
              />
            )}
            <p className="m-0 text-xs text-muted">{small ? tm("onPhone") : tm("drag")}</p>
          </div>
        </div>
        {same && (
          <Notice tone="warn" role="status">
            <span className="flex flex-wrap items-center justify-between gap-2">
              {tm("same", { name: same })}
              <Button
                size="compact-xs"
                variant="default"
                onClick={() => onUse(twin ? ownChoice(twin) : listed!.id)}
              >
                {tm("useIt", { name: same })}
              </Button>
            </span>
          </Notice>
        )}
        <div className="flex flex-wrap items-center justify-end gap-2">
          <p className="m-0 min-w-0 flex-[1_1_260px] text-xs text-muted">
            {tm(named ? "saveInfo" : "saveForAllInfo")}
          </p>
          <Button variant="default" onClick={onBack}>
            {tm("back")}
          </Button>
          <SubmitButton loading={saving} disabled={!!same || unchanged || nameless} reason={reason}>
            {tm(named ? "save" : "saveForAll")}
          </SubmitButton>
        </div>
      </form>
      {/* Out of the window: what moves a window would move it away from the pointer. */}
      {held &&
        createPortal(
          <DragOverlay dropAnimation={null} zIndex={10000}>
            <span className="mini-ghost" aria-hidden="true">
              <IconArrowsMove size={15} />
              {tm(`settings.${held}.label`)}
            </span>
          </DragOverlay>,
          document.body,
        )}
    </DndContext>
  );
}

function Setting({
  id,
  value,
  idle,
  onChange,
}: {
  id: string;
  value: string;
  /** Why it changes nothing now. */
  idle?: string;
  onChange: (value: string) => void;
}) {
  const t = useTranslations("settings.layout.make");
  // Fixed choices, those of contracts/layouts.json: each has its name and its picture.
  const { values: VALUES, phone } = spec(id);
  const help = t(`settings.${id}.help`);
  return (
    <Radio.Group
      label={t(`settings.${id}.label`)}
      description={idle ?? (phone ? help : `${help} ${t("onlyWide")}`)}
      value={value}
      onChange={onChange}
      data-setting={id}
    >
      <div className="layout-values mt-2">
        {VALUES.map((v) => {
          const Mark = ICONS[id]![v]!;
          return (
            <Radio.Card
              key={v}
              value={v}
              disabled={!!idle}
              data-reason-shown
              className="layout-value"
              data-disabled={idle ? "" : undefined}
              data-value={v}
            >
              <Mark size={20} stroke={1.6} aria-hidden="true" />
              {t(`values.${id}.${v}`)}
            </Radio.Card>
          );
        })}
      </div>
    </Radio.Group>
  );
}

function Colour({
  value,
  mine,
  onChange,
}: {
  value: string;
  mine: string;
  onChange: (value: string) => void;
}) {
  const t = useTranslations("settings.layout.make");
  const id = useId();
  const own = value !== "mine";
  return (
    <div role="group" aria-labelledby={id} className="flex flex-col gap-2" data-setting="colour">
      <div>
        <p id={id} className="m-0 text-sm font-medium">
          {t("settings.colour.label")}
        </p>
        <p className="m-0 text-xs text-muted">{t("settings.colour.help")}</p>
      </div>
      <SegmentedControl
        className="self-start"
        size="xs"
        aria-labelledby={id}
        value={own ? "own" : "mine"}
        onChange={(v) => onChange(v === "own" ? mine : "mine")}
        data={[
          { value: "mine", label: t("values.colour.mine") },
          { value: "own", label: t("values.colour.own") },
        ]}
      />
      {own && <AccentPicker accent={accentOf(value)} chosen={value} choose={onChange} />}
    </div>
  );
}

function Slot({ id, at, label }: { id: string; at: number[]; label: string }) {
  const { setNodeRef, isOver } = useDroppable({ id });
  return (
    <div ref={setNodeRef} className="mini-slot" data-over={isOver || undefined} style={placed(at)}>
      {label}
    </div>
  );
}

/** What is not on the screen: put there by dropping it, and back with a press. */
function Away({ held, away, onBack }: { held: Part | null; away: Part[]; onBack: (part: Part) => void }) {
  const t = useTranslations("settings.layout.make");
  const value = held ? AWAY[held] : undefined;
  const { setNodeRef, isOver } = useDroppable({ id: `${held}:${value}`, disabled: !value });
  return (
    <div
      ref={setNodeRef}
      className={`flex min-h-11 flex-wrap items-center gap-2 rounded-xl border px-3 py-1.5 text-xs ${
        value ? "border-dashed border-[var(--accent)]" : "border-line"
      } ${isOver ? "bg-[var(--accent)]/20" : "bg-surface"}`}
      data-testid="layout-away"
    >
      <span className={value ? "font-semibold" : "text-muted"}>
        {held && value ? t(`values.${held}.${value}`) : t(away.length > 0 ? "away" : "nothingAway")}
      </span>
      {!held &&
        away.map((part) => (
          <Explained key={part} info={t("putBackInfo")}>
            <Button size="compact-xs" variant="default" onClick={() => onBack(part)}>
              {t(`settings.${part}.label`)}
            </Button>
          </Explained>
        ))}
    </div>
  );
}
