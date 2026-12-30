"use client";

import { utc, weekStartOf } from "@bragnan/client/calendar";
import { Button, CloseButton, InputBase, type MantineSize } from "@mantine/core";
import { Popover } from "@/components/Popover";
import { DatePicker, TimePicker } from "@mantine/dates";
import { IconCalendar, IconClock } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { type ReactNode, useMemo, useRef, useState } from "react";
import { clockOf, dateNames, fieldNames, nearDays } from "@/lib/dateWords";
import { useTimeZone, zonedParts } from "@/lib/zoned";

/** What a date or a time takes from the field around it: the look is Mantine's. */
type Common = {
  label?: ReactNode;
  description?: ReactNode;
  error?: ReactNode;
  placeholder?: string;
  "aria-label"?: string;
  "data-autofocus"?: boolean;
  "data-reason-shown"?: boolean;
  required?: boolean;
  disabled?: boolean;
  size?: MantineSize;
  className?: string;
};

type DateProps = Common & {
  /** `YYYY-MM-DD`, or nothing. */
  value: string;
  onChange: (value: string) => void;
  clearable?: boolean;
  /** Today, tomorrow and next week in one click, for what is about to happen. */
  near?: boolean;
};

type DateTimeProps = Common & {
  /** `YYYY-MM-DD`, or nothing. */
  date: string;
  /** `HH:MM`, or nothing. */
  time: string;
  onChange: (date: string, time: string) => void;
  clearable?: boolean;
  near?: boolean;
  /** The time may be left out: the date alone is enough. */
  timeOptional?: boolean;
};

type TimeProps = Common & {
  /** `HH:MM`. */
  value: string;
  onChange: (value: string) => void;
};

/** A date people pick in a calendar (AGENTS.md, "Dates"). */
export function DateField({ value, onChange, ...props }: DateProps) {
  return <Field {...props} date={value} onDate={onChange} />;
}

/** A date and its time, in one field. */
export function DateTimeField({ date, time, onChange, timeOptional, ...props }: DateTimeProps) {
  return (
    <Field
      {...props}
      date={date}
      onDate={(d) => onChange(d, d ? time || (timeOptional ? "" : "09:00") : "")}
      clock={{ time, optional: timeOptional, onTime: (t) => onChange(date, t) }}
    />
  );
}

/** A time of the day, typed or picked, on 12 or 24 hours as the language has it. */
export function TimeField({ value, onChange, ...props }: TimeProps) {
  return <Clock {...props} value={value} onChange={onChange} />;
}

function Field({
  date,
  onDate,
  clock,
  clearable,
  near,
  placeholder,
  required,
  ...field
}: Common & {
  date: string;
  onDate: (date: string) => void;
  clock?: { time: string; optional?: boolean; onTime: (time: string) => void };
  clearable?: boolean;
  near?: boolean;
}) {
  const tc = useTranslations("common");
  const t = useTranslations("common.dates");
  const tf = useTranslations("errors.fields");
  const locale = useLocale();
  const format = useFormatter();
  const tz = useTimeZone();
  const [opened, setOpened] = useState(false);
  const names = useMemo(() => dateNames(locale), [locale]);
  const today = zonedParts(new Date(), tz).date;
  // The month on screen: it follows what is chosen, and the arrows leave what is chosen alone.
  const [month, setMonth] = useState(date || today);
  const open = (to: boolean) => {
    if (to) setMonth(date || today);
    setOpened(to);
  };
  const canClear = clearable && !!date && !field.disabled;
  const shown =
    date &&
    (clock?.time
      ? format.dateTime(new Date(`${date}T${clock.time}:00Z`), {
          dateStyle: "medium",
          timeStyle: "short",
          timeZone: "UTC",
        })
      : format.dateTime(utc(date), { dateStyle: "medium", timeZone: "UTC" }));
  const pick = (d: string) => {
    onDate(d);
    setMonth(d);
    // With a time, the date is only the first half.
    if (!clock) setOpened(false);
  };

  return (
    <Popover opened={opened} onChange={setOpened} trapFocus returnFocus position="bottom-start" shadow="md">
      <Popover.Target>
        <InputBase
          {...field}
          component="button"
          type="button"
          pointer
          withAsterisk={required}
          // A button has no `aria-required`: it is said in words.
          aria-description={required ? tf("required") : undefined}
          leftSection={<IconCalendar size={14} aria-hidden="true" />}
          leftSectionPointerEvents="none"
          rightSection={
            canClear ? (
              <CloseButton size="xs" aria-label={t("clear")} onClick={() => onDate("")} />
            ) : undefined
          }
          onClick={() => open(!opened)}
        >
          <span className="block truncate">
            {shown || <span className="text-muted">{placeholder ?? t("none")}</span>}
          </span>
        </InputBase>
      </Popover.Target>
      <Popover.Dropdown aria-label={typeof field.label === "string" ? field.label : field["aria-label"]}>
        <div className="flex flex-col gap-3">
          {near && (
            <div className="flex flex-wrap gap-2">
              {nearDays(today, locale).map((d) => (
                <Button
                  key={d.date}
                  size="compact-xs"
                  variant={d.date === date ? "light" : "default"}
                  aria-pressed={d.date === date}
                  onClick={() => pick(d.date)}
                >
                  {d.name}
                </Button>
              ))}
            </div>
          )}
          <DatePicker
            size="xs"
            // The days near and the time are sometimes wider than seven columns.
            className="self-center"
            value={date || null}
            date={month}
            onDateChange={setMonth}
            onChange={(d) => d && pick(d)}
            firstDayOfWeek={weekStartOf(locale)}
            // Our calendars do not set the weekend apart.
            weekendDays={[]}
            highlightToday
            ariaLabels={{
              monthLevelControl: t("months"),
              yearLevelControl: t("years"),
              nextMonth: t("nextMonth"),
              previousMonth: t("previousMonth"),
              nextYear: t("nextYear"),
              previousYear: t("previousYear"),
              nextDecade: t("nextYears"),
              previousDecade: t("previousYears"),
            }}
            getDayAriaLabel={names.day}
            weekdayFormat={names.weekday}
            monthLabelFormat={names.month}
            yearLabelFormat={names.year}
            monthsListFormat={names.shortMonth}
            yearsListFormat={names.year}
            decadeLabelFormat={(from, to) => `${names.year(from)} – ${names.year(to)}`}
          />
          {clock && (
            <div className="flex items-end gap-2 border-t border-line pt-3">
              <Clock
                className="min-w-0 flex-1"
                size="xs"
                label={clock.optional ? t("timeOptional") : t("time")}
                value={clock.time}
                clearable={clock.optional}
                disabled={!date}
                data-reason-shown
                inPopover
                onChange={clock.onTime}
              />
              <Button size="xs" onClick={() => setOpened(false)}>
                {tc("done")}
              </Button>
            </div>
          )}
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}

function Clock({
  value,
  onChange,
  clearable = false,
  inPopover = false,
  placeholder: _,
  className,
  ...field
}: TimeProps & {
  clearable?: boolean;
  /** Its list stays inside the window it is in: a click there is not a click outside. */
  inPopover?: boolean;
}) {
  const t = useTranslations("common.dates");
  const locale = useLocale();
  const { twelve, am, pm } = useMemo(() => clockOf(locale), [locale]);
  const names = useMemo(() => fieldNames(locale), [locale]);
  // While someone types, the time is not whole yet: nothing is told, and what is left half typed
  // goes back to the time there was.
  const whole = useRef(true);
  const [again, setAgain] = useState(0);
  return (
    // Its hours and minutes are fields of their own: the group says which time they are.
    <div role="group" aria-label={field["aria-label"] ?? words(field.label)} className={className}>
      <TimePicker
        key={again}
        {...field}
        value={value}
        clearable={clearable}
        withDropdown
        format={twelve ? "12h" : "24h"}
        amPmLabels={{ am, pm }}
        hoursInputLabel={names.hour}
        minutesInputLabel={names.minute}
        amPmInputLabel={`${am} / ${pm}`}
        clearButtonProps={{ "aria-label": t("clearTime") }}
        popoverProps={{ withinPortal: !inPopover }}
        leftSection={<IconClock size={14} aria-hidden="true" />}
        onChange={(v) => {
          whole.current = v !== "" || clearable;
          if (v !== "" || clearable) onChange(v);
        }}
        onBlur={() => {
          if (whole.current) return;
          whole.current = true;
          setAgain((n) => n + 1);
        }}
      />
    </div>
  );
}

const words = (label: ReactNode) => (typeof label === "string" ? label : undefined);
