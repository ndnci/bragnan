"use client";

import { Button, Switch, Textarea, TextInput } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useCalendarEvent,
  useCreateCalendarEvent,
  useDeleteCalendarEvent,
  useUpdateCalendarEvent,
  type CalendarAccount,
  type CalendarEvent,
  type CalendarEventBody,
  type CalendarInfo,
  type CalendarRepeat,
} from "@/lib/api";
import { addDays } from "@bragnan/client/calendar";
import { fieldErrors } from "@/lib/errors";
import { zonedParts, zonedToIso } from "@/lib/zoned";
import { DateField, DateTimeField } from "../../DateField";
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { ListSkeleton, useNotify } from "../ui";
import { Select } from "../../Select";

/** What the form opens on: an existing event, or a new one at a day and time. */
export type Draft =
  { eventId: string; day?: undefined; time?: undefined } | { eventId?: undefined; day: string; time: string };

interface Values {
  calendarId: string;
  title: string;
  allDay: boolean;
  startDate: string;
  startTime: string;
  endDate: string;
  endTime: string;
  repeat: CalendarRepeat | "none";
  location: string;
  description: string;
}

function plusHour(date: string, time: string): [string, string] {
  const h = Number(time.slice(0, 2)) + 1;
  return h >= 24
    ? [addDays(date, 1), `00${time.slice(2)}`]
    : [date, `${String(h).padStart(2, "0")}${time.slice(2)}`];
}

/** Where the end goes when the start moves: the event keeps its length. */
function follow(v: Values, startDate: string, startTime: string): [string, string] {
  const at = (date: string, time: string) => Date.parse(`${date}T${time}:00Z`);
  const length = at(v.endDate, v.endTime) - at(v.startDate, v.startTime);
  if (!Number.isFinite(length)) return [startDate, startTime];
  const end = new Date(at(startDate, startTime) + length).toISOString();
  return [end.slice(0, 10), end.slice(11, 16)];
}

/** The form's values for an event, in the person's zone; an all-day end is its last day. */
function valuesOf(e: CalendarEvent, tz: string): Values {
  const base = {
    calendarId: e.calendar_id,
    title: e.title,
    repeat: "none" as const,
    location: e.location ?? "",
    description: e.description ?? "",
  };
  if (e.all_day) {
    const last = addDays(e.end.slice(0, 10), -1);
    return {
      ...base,
      allDay: true,
      startDate: e.start.slice(0, 10),
      startTime: "09:00",
      endDate: last < e.start.slice(0, 10) ? e.start.slice(0, 10) : last,
      endTime: "10:00",
    };
  }
  const s = zonedParts(e.start, tz);
  const en = zonedParts(e.end, tz);
  return { ...base, allDay: false, startDate: s.date, startTime: s.time, endDate: en.date, endTime: en.time };
}

/** A new event at `day` and `time`, an hour long, in the person's own calendar. */
function fresh(day: string, time: string, calendars: CalendarInfo[]): Values {
  const own =
    calendars.find((c) => c.writable && c.shown && c.is_primary) ?? calendars.find((c) => c.writable);
  const [endDate, endTime] = plusHour(day, time);
  return {
    calendarId: own?.id ?? "",
    title: "",
    allDay: false,
    startDate: day,
    startTime: time,
    endDate,
    endTime,
    repeat: "none",
    location: "",
    description: "",
  };
}

/** Creates, changes or deletes an event; read-only events are shown, not edited. */
export function EventForm({
  draft,
  calendars,
  accounts,
  tz,
  onClose,
}: {
  draft: Draft;
  calendars: CalendarInfo[];
  accounts: CalendarAccount[];
  tz: string;
  onClose: () => void;
}) {
  const t = useTranslations("calendar");
  const event = useCalendarEvent(draft.eventId ?? null);
  const title = draft.eventId ? t("form.editTitle") : t("form.newTitle");
  return (
    <FormModal opened onClose={onClose} title={title}>
      {draft.day !== undefined ? (
        <Form
          initial={fresh(draft.day, draft.time, calendars)}
          calendars={calendars}
          accounts={accounts}
          tz={tz}
          onClose={onClose}
        />
      ) : event.data ? (
        <Form
          existing={event.data}
          initial={valuesOf(event.data, tz)}
          calendars={calendars}
          accounts={accounts}
          tz={tz}
          onClose={onClose}
        />
      ) : event.isError ? (
        <p className="m-0 text-sm">{t("form.gone")}</p>
      ) : (
        <ListSkeleton rows={2} />
      )}
    </FormModal>
  );
}

function Form({
  existing,
  initial,
  calendars,
  accounts,
  tz,
  onClose,
}: {
  existing?: CalendarEvent;
  initial: Values;
  calendars: CalendarInfo[];
  accounts: CalendarAccount[];
  tz: string;
  onClose: () => void;
}) {
  const t = useTranslations("calendar");
  const tc = useTranslations();
  const format = useFormatter();
  const notify = useNotify();
  const create = useCreateCalendarEvent();
  const update = useUpdateCalendarEvent();
  const remove = useDeleteCalendarEvent();
  const [v, setV] = useState<Values>(initial);
  const set = <K extends keyof Values>(k: K, value: Values[K]) => setV((x) => ({ ...x, [k]: value }));
  const calendar = calendars.find((c) => c.id === v.calendarId);
  const account = accounts.find((a) => a.id === calendar?.account_id);
  const readOnly = existing !== undefined && !calendar?.writable;
  const saving = existing ? update : create;
  const errs = fieldErrors(saving.error, tc);
  const outlook = account?.kind === "microsoft";
  const changed = JSON.stringify(v) !== JSON.stringify(initial);

  /** The end moves with the start, keeping the length. */
  const start = (startDate: string, startTime: string) =>
    setV((x) => {
      const [endDate, endTime] = follow(x, startDate, startTime);
      return { ...x, startDate, startTime, endDate, endTime };
    });

  const body = (): CalendarEventBody => {
    const start = v.allDay ? v.startDate : zonedToIso(v.startDate, v.startTime, tz);
    const end = v.allDay ? addDays(v.endDate, 1) : zonedToIso(v.endDate, v.endTime, tz);
    return {
      calendar_id: existing ? null : v.calendarId,
      title: v.title,
      description: v.description || null,
      location: v.location || null,
      all_day: v.allDay,
      start,
      end,
      time_zone: tz,
      repeat: !existing && v.repeat !== "none" ? v.repeat : null,
    };
  };
  const done = (message: string) => {
    notify.saved(message);
    onClose();
  };
  const failed = (err: unknown) => {
    if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
  };

  if (readOnly) {
    return (
      <div className="flex flex-col gap-3 text-sm">
        <h4 className="m-0 text-base font-semibold">{existing!.title || t("untitled")}</h4>
        <p className="m-0 text-muted">
          {v.allDay
            ? format.dateTimeRange(new Date(`${v.startDate}T00:00:00Z`), new Date(`${v.endDate}T00:00:00Z`), {
                dateStyle: "full",
                timeZone: "UTC",
              })
            : format.dateTimeRange(new Date(existing!.start), new Date(existing!.end), {
                dateStyle: "full",
                timeStyle: "short",
                timeZone: tz,
              })}
        </p>
        {existing!.location && <p className="m-0">{existing!.location}</p>}
        {existing!.description && <p className="m-0 whitespace-pre-wrap text-xs">{existing!.description}</p>}
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs text-muted">{calendar?.name}</span>
          <InfoBadge info={t("form.readOnlyInfo")} variant="light" color="gray">
            {t("form.readOnly")}
          </InfoBadge>
          {existing!.rrule && (
            <InfoBadge info={t("form.repeatsInfo")} variant="outline">
              {t("form.repeats")}
            </InfoBadge>
          )}
        </div>
        <div className="flex justify-end">
          <Button variant="default" onClick={onClose}>
            {tc("common.close")}
          </Button>
        </div>
      </div>
    );
  }

  const writable = calendars.filter((c) => c.writable);
  const missing = !v.title.trim() ? t("form.needsTitle") : !v.calendarId ? t("form.needsCalendar") : null;
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (existing) {
          update.mutate(
            { id: existing.id, body: body() },
            { onSuccess: () => done(t("form.saved")), onError: failed },
          );
        } else {
          create.mutate(body(), { onSuccess: () => done(t("form.created")), onError: failed });
        }
      }}
    >
      <TextInput
        label={t("form.title")}
        required
        data-autofocus
        maxLength={300}
        value={v.title}
        error={errs.title}
        onChange={(e) => set("title", e.currentTarget.value)}
      />
      <DisabledReason className="block" reason={existing ? t("form.calendarFixed") : null}>
        <Select
          label={t("form.calendar")}
          data={writable.map((c) => ({ value: c.id, label: c.name }))}
          value={v.calendarId || null}
          allowDeselect={false}
          disabled={Boolean(existing)}
          error={errs.calendar_id}
          onChange={(id) => setV((x) => ({ ...x, calendarId: id ?? "", repeat: "none" }))}
        />
      </DisabledReason>
      <Switch
        label={t("form.allDay")}
        checked={v.allDay}
        onChange={(e) => {
          const allDay = e.currentTarget.checked;
          setV((x) => ({
            ...x,
            allDay,
            endDate: allDay && x.endDate < x.startDate ? x.startDate : x.endDate,
          }));
        }}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        {v.allDay ? (
          <>
            <DateField
              label={t("form.startDate")}
              required
              near={!existing}
              value={v.startDate}
              error={errs.start}
              onChange={(date) => start(date, v.startTime)}
            />
            <DateField
              label={t("form.lastDay")}
              required
              value={v.endDate}
              error={errs.end}
              onChange={(date) => set("endDate", date)}
            />
          </>
        ) : (
          <>
            <DateTimeField
              label={t("form.starts")}
              required
              near={!existing}
              date={v.startDate}
              time={v.startTime}
              error={errs.start}
              onChange={start}
            />
            <DateTimeField
              label={t("form.ends")}
              required
              date={v.endDate}
              time={v.endTime}
              error={errs.end}
              onChange={(endDate, endTime) => setV((x) => ({ ...x, endDate, endTime }))}
            />
          </>
        )}
      </div>
      {existing ? (
        existing.rrule && (
          <p className="m-0 text-xs text-muted" role="note">
            {account?.kind === "microsoft" ? t("form.seriesOutlook") : t("form.series")}
          </p>
        )
      ) : (
        <DisabledReason className="block" reason={outlook ? t("form.repeatOutlook") : null}>
          <Select
            label={t("form.repeat")}
            value={v.repeat}
            allowDeselect={false}
            disabled={outlook}
            error={errs.repeat}
            data={(["none", "daily", "weekly", "monthly", "yearly"] as const).map((r) => ({
              value: r,
              label: t(`form.repeatOptions.${r}`),
            }))}
            onChange={(r) => set("repeat", (r ?? "none") as Values["repeat"])}
          />
        </DisabledReason>
      )}
      <TextInput
        label={t("form.location")}
        maxLength={500}
        value={v.location}
        error={errs.location}
        onChange={(e) => set("location", e.currentTarget.value)}
      />
      <Textarea
        label={t("form.description")}
        autosize
        minRows={2}
        maxRows={8}
        maxLength={8000}
        value={v.description}
        error={errs.description}
        onChange={(e) => set("description", e.currentTarget.value)}
      />
      <p className="m-0 text-xs text-muted">{t("form.zone", { zone: tz })}</p>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {existing ? (
          <Button
            variant="subtle"
            color="red"
            loading={remove.isPending}
            onClick={async () => {
              const message = existing.rrule ? t("form.deleteSeriesConfirm") : t("form.deleteConfirm");
              if (await confirmAction({ message, confirmLabel: t("form.delete") })) {
                remove.mutate(existing.id, {
                  onSuccess: () => done(t("form.deleted")),
                  onError: notify.error,
                });
              }
            }}
          >
            {t("form.delete")}
          </Button>
        ) : (
          <span />
        )}
        <FormActions onCancel={onClose}>
          <SubmitButton
            loading={saving.isPending}
            disabled={Boolean(missing) || (Boolean(existing) && !changed)}
            reason={missing ?? tc("common.nothingChanged")}
          >
            {existing ? tc("common.save") : t("form.create")}
          </SubmitButton>
        </FormActions>
      </div>
    </form>
  );
}
