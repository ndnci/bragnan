"use client";

import "@mantine/charts/styles.layer.css";
import "../answer/views/views.css";
import { BarChart, LineChart } from "@mantine/charts";
import { Button, SegmentedControl, Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  average,
  localDay,
  MEASURES,
  nightHours,
  timeline,
  workoutOf,
  type Measure,
} from "@bragnan/client/health";
import type { Schemas } from "@bragnan/sdk";
import { IconBrandAndroid, IconBrandApple, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Notice } from "@/components/Notice";
import { useDeleteHealthData, useHealthData, useHealthDays } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useHealthOnline } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { GuideLink } from "../Explain";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

type Overview = Schemas["HealthDataOverview"];
type Phone = Schemas["HealthPhone"];

/** Days drawn. */
const SHOWN = 30;

/** My Bragnan → Health data (ADR-0217): what the person's phone sent, and which models may read it. */
export function HealthDataSettings() {
  const t = useTranslations("healthData");
  const tc = useTranslations();
  const { data, error, isLoading } = useHealthData();
  if (isLoading) return <ListSkeleton />;
  if (error || !data) return <Notice>{errorMessage(error, tc)}</Notice>;
  return (
    <div className="flex flex-col gap-4">
      {!data.on && (
        <Alert color="blue" variant="light">
          {t("off")}
        </Alert>
      )}
      <Card id="health-phones" title={t("title")} intro={t("intro")}>
        {data.phones.length === 0 ? <Empty>{t("empty")}</Empty> : <Phones phones={data.phones} />}
        <GuideLink page="docs/guide/health-data" />
      </Card>
      <Readers data={data} />
      {data.phones.length > 0 && <Days />}
    </div>
  );
}

function useDay() {
  const format = useFormatter();
  return (iso: string, year = false) =>
    format.dateTime(new Date(`${iso}T12:00:00Z`), {
      day: "numeric",
      month: "short",
      year: year ? "numeric" : undefined,
      timeZone: "UTC",
    });
}

function Phones({ phones }: { phones: Phone[] }) {
  const t = useTranslations("healthData");
  const ago = useRelativeTime();
  const day = useDay();
  const notify = useNotify();
  const sure = useSure();
  const remove = useDeleteHealthData();
  return (
    <>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("phones")}>
        {phones.map((p) => {
          const Mark = p.source === "apple" ? IconBrandApple : IconBrandAndroid;
          return (
            <li
              key={p.source}
              className="flex items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <Mark size={20} stroke={1.6} aria-hidden="true" className="shrink-0 text-muted" />
              <span className="min-w-0 text-xs text-muted">
                <span className="block text-[13px] font-medium text-ink">
                  {t(p.source === "apple" ? "apple" : "android")}
                </span>
                {t("facts", { count: p.days, from: day(p.first_day, true), to: day(p.last_day, true) })}
                {" · "}
                {t("sent", { ago: ago(p.sent_at) })}
              </span>
            </li>
          );
        })}
      </ul>
      <Button
        className="self-start"
        size="xs"
        variant="subtle"
        color="red"
        leftSection={<IconTrash size={14} aria-hidden="true" />}
        loading={remove.isPending}
        onClick={() =>
          sure("healthData", {}, () =>
            remove.mutate(undefined, { onSuccess: () => notify.saved(t("deleted")), onError: notify.error }),
          )
        }
      >
        {t("delete")}
      </Button>
    </>
  );
}

/** Which models may read it: those of the person's own network, and others when they say so. */
function Readers({ data }: { data: Overview }) {
  const t = useTranslations("healthData.readers");
  const format = useFormatter();
  const openSettings = useUi((s) => s.openSettings);
  const sure = useSure();
  const [online, setOnline] = useHealthOnline();
  const services = data.online_services;
  const names = services?.length ? format.list(services) : "";
  return (
    <Card id="health-readers" title={t("title")} intro={t("intro")}>
      {!services ? (
        <Notice tone="warn">{t("noModel")}</Notice>
      ) : services.length === 0 ? (
        <Notice tone="ok">{t("local")}</Notice>
      ) : (
        <Notice tone="warn">{t(online ? "onlineAllowed" : "online", { names })}</Notice>
      )}
      {!!names && !online && (
        <Button className="self-start" size="xs" variant="default" onClick={() => openSettings("models")}>
          {t("models")}
        </Button>
      )}
      <Switch
        label={t("allow")}
        description={t("allowHint")}
        checked={online}
        onChange={(e) =>
          e.currentTarget.checked ? sure("healthOnline", {}, () => setOnline(true)) : setOnline(false)
        }
      />
      {data.phones.some((p) => p.source === "apple") && (
        <Alert color="gray" variant="light">
          {t("apple")}
        </Alert>
      )}
    </Card>
  );
}

function Days() {
  const t = useTranslations("healthData.days");
  const tc = useTranslations();
  const tm = useTranslations("healthData.measures");
  const tw = useTranslations("healthData.workouts");
  const format = useFormatter();
  const day = useDay();
  const [measure, setMeasure] = useState<Measure>("steps");
  const now = new Date();
  const today = localDay(now);
  const from = localDay(new Date(now.getFullYear(), now.getMonth(), now.getDate() - (SHOWN - 1)));
  const found = useHealthDays(from, today);
  const days = found.data ?? [];
  const line = timeline(days, measure, SHOWN, today);
  const usual = average(line);
  const hours = nightHours(line);

  const said = (v: number) => {
    if (measure === "steps") return format.number(v, { maximumFractionDigits: 0 });
    if (measure === "sleep") {
      const m = Math.round(v);
      return t("hours", { hours: Math.floor(m / 60), minutes: String(m % 60).padStart(2, "0") });
    }
    if (measure === "heart") return t("beats", { count: Math.round(v) });
    return format.number(v, { style: "unit", unit: "kilogram", maximumFractionDigits: 1 });
  };
  const workouts = days.flatMap((d) =>
    (d.workouts ?? []).map((w, i) => ({ ...w, day: d.day, id: `${d.day}-${i}` })),
  );
  const chart = {
    h: 190,
    data: line.map((d) => ({ day: day(d.day), value: d.value })),
    dataKey: "day",
    series: [{ name: "value", label: tm(measure), color: "var(--chart-1)" }],
    valueFormatter: said,
    xAxisProps: { interval: "equidistantPreserveStart" as const, minTickGap: 24 },
    gridAxis: "x" as const,
    tickLine: "none" as const,
  };

  return (
    <Card id="health-days" title={t("title")} intro={t("intro")}>
      <SegmentedControl
        data-views
        className="self-start"
        size="xs"
        aria-label={t("measure")}
        value={measure}
        onChange={(v) => setMeasure(v as Measure)}
        data={MEASURES.map((value) => ({ value, label: tm(value) }))}
      />
      {found.error ? (
        <Notice>{errorMessage(found.error, tc)}</Notice>
      ) : found.isLoading ? (
        <ListSkeleton />
      ) : usual === null ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <>
          <p className="m-0 text-sm" aria-live="polite">
            {t("average", { value: said(usual) })}
          </p>
          <div dir="ltr" role="img" aria-label={t("chart", { measure: tm(measure), value: said(usual) })}>
            {measure === "steps" || measure === "sleep" ? (
              <BarChart
                {...chart}
                yAxisProps={{
                  width: 64,
                  ...(measure === "sleep" ? { ticks: hours, domain: [0, hours.at(-1)!] } : { tickCount: 4 }),
                }}
              />
            ) : (
              <LineChart
                {...chart}
                connectNulls
                curveType="monotone"
                yAxisProps={{ width: 64, tickCount: 4, domain: ["dataMin - 2", "dataMax + 2"] }}
              />
            )}
          </div>
        </>
      )}
      {workouts.length > 0 && (
        <section aria-label={t("workouts")} className="flex flex-col gap-2">
          <h4 className="m-0 text-sm font-semibold">{t("workouts")}</h4>
          <ul className="m-0 flex list-none flex-col gap-1 p-0 text-[13px]">
            {workouts.slice(0, 12).map((w) => (
              <li key={w.id} className="flex items-baseline justify-between gap-3">
                <span>{tw(workoutOf(w.kind))}</span>
                <span className="text-xs text-muted">
                  {day(w.day)} · {t("minutes", { count: w.minutes })}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </Card>
  );
}
