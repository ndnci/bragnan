"use client";

import { ActionIcon, Button, Input, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import { IconCheck, IconPlus, IconTrash } from "@tabler/icons-react";
import { useFormatter, useLocale, useNow, useTranslations } from "next-intl";
import { utc, weekStartOf } from "@bragnan/client/calendar";
import { habitsOf, MOST_HABITS, timesOf, type Habit } from "@bragnan/client/habits";
import { ITEM_WORDS, type TileConfig, type TileItem } from "@bragnan/client/pages";
import { useHabits, useTickHabit, type Page, type PageTile } from "@/lib/pages";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { DisabledReason, Explained } from "../Explain";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { Failed } from "./parts";
import { TileSkeleton } from "./Waiting";

/** What somebody wants to do each day, or some days of a week. The days they did are theirs: nobody else who sees the page reads them. */
export function HabitsTile({ page, tile, config }: { page: Page; tile: PageTile; config: TileConfig }) {
  const t = useTranslations("pages.habits");
  const locale = useLocale();
  const tz = useTimeZone();
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const days = useHabits(page.id, tile.id);
  const tick = useTickHabit(page.id, tile.id);
  const notify = useNotify();
  if (days.isError && !days.data) return <Failed error={days.error} />;
  if (!days.data) return <TileSkeleton kind="habits" />;
  return (
    <ul className="m-0 flex list-none flex-col gap-4 p-0 pt-1" aria-label={t("list")}>
      {habitsOf(config, days.data.days, today, weekStartOf(locale)).map((habit) => (
        <Line
          key={habit.id}
          habit={habit}
          day={today}
          onTick={(day, on) => tick.mutate({ item: habit.id, day, on }, { onError: notify.error })}
        />
      ))}
    </ul>
  );
}

function Line({
  habit,
  day: today,
  onTick,
}: {
  habit: Habit;
  day: string;
  onTick: (day: string, on: boolean) => void;
}) {
  const t = useTranslations("pages.habits");
  const format = useFormatter();
  const daily = habit.times === 7;
  const row = daily ? "days" : "weeks";
  return (
    <li className="flex flex-col gap-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <span className="min-w-0 text-sm font-medium [overflow-wrap:anywhere]" dir="auto">
          {habit.text}
        </span>
        <span className="shrink-0 text-xs tabular-nums text-muted">
          {!daily && t("count", { count: habit.count, times: habit.times })}
          {!daily && habit.streak > 0 && " · "}
          {habit.streak > 0 && t(row, { count: habit.streak })}
        </span>
      </div>
      <div className="flex gap-1.5">
        {habit.week.map(({ day, done, ahead }) => {
          const named = format.dateTime(utc(day), {
            weekday: "long",
            day: "numeric",
            month: "long",
            timeZone: "UTC",
          });
          return (
            <DisabledReason
              key={day}
              className="flex flex-1"
              reason={ahead ? t("ahead", { day: named }) : null}
              info={named}
            >
              <UnstyledButton
                className={`grid h-8 w-full place-items-center rounded-lg text-xs ${
                  done
                    ? "bg-accent text-[var(--mantine-color-body)]"
                    : "bg-[color-mix(in_srgb,var(--accent)_13%,transparent)] text-muted"
                } ${day === today ? "outline-2 outline-offset-2 outline-[color-mix(in_srgb,var(--accent)_55%,transparent)]" : ""} ${
                  ahead ? "cursor-default opacity-45" : ""
                }`}
                aria-pressed={done}
                aria-label={t("day", { name: habit.text, day: named })}
                aria-current={day === today ? "date" : undefined}
                disabled={ahead}
                onClick={() => onTick(day, !done)}
              >
                {done ? (
                  <IconCheck size={16} stroke={2.6} aria-hidden="true" />
                ) : (
                  format.dateTime(utc(day), { weekday: "narrow", timeZone: "UTC" })
                )}
              </UnstyledButton>
            </DisabledReason>
          );
        })}
      </div>
    </li>
  );
}

const NEW: TileItem = { text: "" };

/** The habits, and how many days of a week each of them is for. */
export function HabitFields({
  config,
  error,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.habits");
  const tips = useTranslations("tips.pages");
  const items = config.items?.length ? config.items : [NEW];
  const put = (now: TileItem[]) => onChange({ ...config, items: now });
  const change = (i: number, item: TileItem) => put(items.map((x, n) => (n === i ? item : x)));
  return (
    <Input.Wrapper label={t("title")} description={t("about")} error={error} labelElement="div">
      <ul className="m-0 mt-2 flex list-none flex-col gap-2 p-0">
        {items.map((item, i) => (
          <li key={item.id ?? `new-${i}`} className="flex items-center gap-2">
            <TextInput
              className="min-w-0 flex-1"
              data-autofocus={i === 0 || undefined}
              aria-label={t("name", { n: i + 1 })}
              placeholder={t("nameHint")}
              maxLength={ITEM_WORDS}
              value={item.text}
              onChange={(e) => change(i, { ...item, text: e.currentTarget.value })}
            />
            <Select
              className="w-40 shrink-0"
              aria-label={t("often", { n: i + 1 })}
              allowDeselect={false}
              value={`${timesOf(item)}`}
              data={[7, 6, 5, 4, 3, 2, 1].map((n) => ({ value: `${n}`, label: t("times", { count: n }) }))}
              onChange={(n) => {
                const { times: _, ...rest } = item;
                change(i, n === "7" ? rest : { ...rest, times: Number(n) });
              }}
            />
            {items.length > 1 && (
              <Tooltip label={t("remove", { n: i + 1 })}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size={36}
                  aria-label={t("remove", { n: i + 1 })}
                  onClick={() => put(items.filter((_, n) => n !== i))}
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            )}
          </li>
        ))}
      </ul>
      {items.length < MOST_HABITS && (
        <Explained info={tips("habitNew")}>
          <Button
            className="mt-2"
            size="compact-sm"
            variant="subtle"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => put([...items, NEW])}
          >
            {t("add")}
          </Button>
        </Explained>
      )}
    </Input.Wrapper>
  );
}
