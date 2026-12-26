"use client";

import { Button, Menu, SegmentedControl, Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronDown, IconDownload, IconTable } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useCan } from "@/lib/access";
import { useExportStats, useMe, useStats, type Stats } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { formatMoney } from "@bragnan/client/money";
import { rolledUpSince } from "@/lib/stats";
import { Card, Empty, useNotify, PanelSkeleton } from "./ui";

const PERIODS = ["7", "30", "90", "365"] as const;
type Metric = "cost" | "tokens" | "runs";
type Group = "model" | "provider" | "agent" | "user" | "workspace";

/** Statistics (W-012): usage, cost, runs and storage over a period, with exports. */
export default function StatsPanel() {
  const t = useTranslations("stats");
  const tc = useTranslations();
  const admin = useCan("limits");
  const [days, setDays] = useState<(typeof PERIODS)[number]>("30");
  const [everyone, setEveryone] = useState(false);
  const stats = useStats(Number(days), everyone && admin);
  const exporter = useExportStats();
  const notify = useNotify();

  const download = (format: "csv" | "json") =>
    exporter.mutate(
      { days: Number(days), everyone: everyone && admin, format },
      {
        onSuccess: (text) => {
          const type = format === "csv" ? "text/csv" : "application/json";
          const url = URL.createObjectURL(new Blob([text], { type }));
          const a = document.createElement("a");
          a.href = url;
          a.download = `bragnan-usage-${stats.data?.from ?? ""}-${stats.data?.to ?? ""}.${format}`;
          a.click();
          URL.revokeObjectURL(url);
          notify.saved(t("exported"));
        },
        onError: notify.error,
      },
    );

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <SegmentedControl
            size="xs"
            value={days}
            onChange={(v) => setDays(v as (typeof PERIODS)[number])}
            aria-label={t("period")}
            data={PERIODS.map((p) => ({ value: p, label: t("days", { count: Number(p) }) }))}
          />
          {admin && (
            <Switch
              size="sm"
              label={t("everyone")}
              checked={everyone}
              onChange={(e) => setEveryone(e.currentTarget.checked)}
            />
          )}
        </div>
        <Menu position="bottom-end">
          <Menu.Target>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconDownload size={14} />}
              rightSection={<IconChevronDown size={12} />}
              loading={exporter.isPending}
            >
              {t("export")}
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Item onClick={() => download("csv")}>{t("exportCsv")}</Menu.Item>
            <Menu.Item onClick={() => download("json")}>{t("exportJson")}</Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </div>

      {stats.isPending ? (
        <PanelSkeleton rows={4} />
      ) : stats.isError ? (
        <Alert color="red">{errorMessage(stats.error, tc)}</Alert>
      ) : (
        <Body data={stats.data} />
      )}
    </div>
  );
}

function Body({ data }: { data: Stats }) {
  const t = useTranslations("stats");
  const format = useFormatter();
  const money = (m: number) => formatMoney(format, m, data.currency);
  const num = (n: number) => format.number(n, { notation: n >= 100_000 ? "compact" : "standard" });
  const bytes = (n: number) =>
    n >= 2 ** 30
      ? format.number(n / 2 ** 30, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 })
      : format.number(n / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 1 });
  const ms = (v: number | null | undefined) =>
    v == null
      ? "—"
      : v >= 1000
        ? format.number(v / 1000, { style: "unit", unit: "second", maximumFractionDigits: 1 })
        : format.number(v, { style: "unit", unit: "millisecond", maximumFractionDigits: 0 });
  const tot = data.totals;

  return (
    <>
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Tile label={t("cost")} value={money(tot.cost_micros)}>
          {tot.unpriced_calls > 0
            ? t("unpriced", { count: tot.unpriced_calls })
            : t("calls", { count: tot.calls })}
        </Tile>
        <Tile label={t("tokens")} value={num(tot.tokens_in + tot.tokens_out)}>
          {t("tokensSplit", { input: num(tot.tokens_in), output: num(tot.tokens_out) })}
        </Tile>
        <Tile label={t("runs")} value={num(data.runs.total)}>
          {t("runsFailed", { count: data.runs.failed })}
        </Tile>
        <Tile label={t("storage")} value={bytes(data.storage_bytes)}>
          {t("storageHelp")}
        </Tile>
      </div>

      <DailyChart data={data} money={money} num={num} />

      <Breakdowns data={data} money={money} num={num} />

      <div className="grid gap-3 md:grid-cols-2">
        <Card id="stats-runs" title={t("runsTitle")} intro={t("runsIntro")}>
          <dl className="m-0 grid grid-cols-2 gap-x-4 gap-y-2 text-sm">
            <Fact label={t("succeeded")} value={num(data.runs.succeeded)} />
            <Fact label={t("failed")} value={num(data.runs.failed)} />
            <Fact label={t("cancelled")} value={num(data.runs.cancelled)} />
            <Fact label={t("open")} value={num(data.runs.open)} />
            <Fact label={t("automation")} value={num(data.runs.automation)} />
            <Fact label={t("median")} value={ms(data.runs.p50_ms)} />
            <Fact label={t("p95")} value={ms(data.runs.p95_ms)} />
          </dl>
        </Card>
        <Card id="stats-costs" title={t("costsTitle")} intro={t("costsIntro")}>
          <dl className="m-0 grid grid-cols-2 gap-x-4 gap-y-2 text-sm">
            <Fact label={t("reported")} value={money(tot.cost_micros - tot.estimated_cost_micros)} />
            <Fact label={t("estimated")} value={money(tot.estimated_cost_micros)} />
            <Fact label={t("estimatedCalls")} value={num(tot.estimated_calls)} />
            <Fact label={t("unpricedCalls")} value={num(tot.unpriced_calls)} />
            <Fact label={t("cachedTokens")} value={num(tot.cached_tokens)} />
            <Fact label={t("savings")} value={money(tot.savings_micros)} />
          </dl>
          <p className="m-0 text-xs text-muted">{t("savingsMethod")}</p>
        </Card>
      </div>
      {/* Only when the period shown reaches back that far: otherwise nothing here comes from it. */}
      {rolledUpSince(data.from, data.detail_from) && (
        <p className="m-0 text-xs text-muted">
          {t("rolledUp", { date: format.dateTime(new Date(data.detail_from), { dateStyle: "medium" }) })}
        </p>
      )}
    </>
  );
}

function Tile({ label, value, children }: { label: string; value: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1 rounded-2xl border border-line bg-bg p-4">
      <span className="text-xs text-muted">{label}</span>
      <b className="text-[22px] font-semibold tracking-[-0.6px]">{value}</b>
      <span className="text-xs text-muted">{children}</span>
    </div>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-col">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="m-0 font-medium">{value}</dd>
    </div>
  );
}

const CHART_H = 140;

function DailyChart({
  data,
  money,
  num,
}: {
  data: Stats;
  money: (m: number) => string;
  num: (n: number) => string;
}) {
  const t = useTranslations("stats");
  const format = useFormatter();
  const [metric, setMetric] = useState<Metric>("cost");
  const [table, setTable] = useState(false);
  const [hover, setHover] = useState<number | null>(null);
  const value = (d: Stats["days"][number]) =>
    metric === "cost" ? d.cost_micros : metric === "tokens" ? d.tokens : d.runs;
  const show = (v: number) => (metric === "cost" ? money(v) : num(v));
  const max = Math.max(1, ...data.days.map(value));
  const n = data.days.length;
  const day = (iso: string) =>
    format.dateTime(new Date(`${iso}T00:00:00Z`), { dateStyle: "medium", timeZone: "UTC" });
  const total = data.days.reduce((s, d) => s + value(d), 0);
  const focus = hover != null ? data.days[hover] : null;

  return (
    <Card
      id="stats-daily"
      title={t("dailyTitle")}
      intro={t("dailyIntro")}
      actions={
        <>
          <SegmentedControl
            size="xs"
            value={metric}
            onChange={(v) => setMetric(v as Metric)}
            aria-label={t("metric")}
            data={(["cost", "tokens", "runs"] as const).map((m) => ({ value: m, label: t(m) }))}
          />
          <Button
            size="compact-xs"
            variant={table ? "light" : "default"}
            leftSection={<IconTable size={12} />}
            aria-pressed={table}
            onClick={() => setTable((v) => !v)}
          >
            {t("asTable")}
          </Button>
        </>
      }
    >
      {total === 0 ? (
        <Empty>{t("nothing")}</Empty>
      ) : table ? (
        <div className="max-h-64 overflow-auto">
          <table className="w-full text-start text-sm">
            <thead className="text-xs text-muted">
              <tr>
                <th className="py-1 font-medium">{t("day")}</th>
                <th className="py-1 text-end font-medium">{t(metric)}</th>
              </tr>
            </thead>
            <tbody>
              {data.days
                .filter((d) => value(d) > 0)
                .map((d) => (
                  <tr key={d.day} className="border-t border-line">
                    <td className="py-1">{day(d.day)}</td>
                    <td className="py-1 text-end tabular-nums">{show(value(d))}</td>
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <p className="m-0 h-5 text-xs text-muted" aria-live="polite">
            {focus ? `${day(focus.day)} · ${show(value(focus))}` : t("totalFor", { value: show(total) })}
          </p>
          <svg
            viewBox={`0 0 ${n * 10} ${CHART_H}`}
            preserveAspectRatio="none"
            className="h-[140px] w-full"
            role="img"
            aria-label={t("chartLabel", { metric: t(metric), value: show(total) })}
            onMouseLeave={() => setHover(null)}
          >
            <line
              x1={0}
              x2={n * 10}
              y1={CHART_H - 0.5}
              y2={CHART_H - 0.5}
              className="stroke-line"
              strokeWidth={1}
            />
            {data.days.map((d, i) => {
              const v = value(d);
              const h = v === 0 ? 0 : Math.max(2, (v / max) * (CHART_H - 4));
              return (
                <g key={d.day} onMouseEnter={() => setHover(i)}>
                  {/* Hit target: the whole column, wider than the mark. */}
                  <rect x={i * 10} y={0} width={10} height={CHART_H} fill="transparent" />
                  {h > 0 && (
                    <rect
                      x={i * 10 + 1}
                      y={CHART_H - h}
                      width={8}
                      height={h}
                      rx={Math.min(2, h / 2)}
                      className="fill-accent"
                      opacity={hover == null || hover === i ? 1 : 0.45}
                    />
                  )}
                </g>
              );
            })}
          </svg>
          <div className="flex justify-between text-xs text-muted">
            <span>{day(data.from)}</span>
            <span>{day(data.to)}</span>
          </div>
        </div>
      )}
    </Card>
  );
}

function Breakdowns({
  data,
  money,
  num,
}: {
  data: Stats;
  money: (m: number) => string;
  num: (n: number) => string;
}) {
  const t = useTranslations("stats");
  const groups: Group[] = data.everyone
    ? ["model", "provider", "agent", "user", "workspace"]
    : ["model", "provider", "agent", "workspace"];
  const [group, setGroup] = useState<Group>("model");
  const current = groups.includes(group) ? group : "model";
  const rows = {
    model: data.by_model,
    provider: data.by_provider,
    agent: data.by_agent,
    user: data.by_user,
    workspace: data.by_workspace,
  }[current];
  const byCost = rows.some((r) => r.cost_micros > 0);
  const measure = (r: (typeof rows)[number]) => (byCost ? r.cost_micros : r.tokens);
  const total = Math.max(
    1,
    rows.reduce((s, r) => s + measure(r), 0),
  );

  return (
    <Card
      id="stats-breakdown"
      title={t("breakdownTitle")}
      intro={t(byCost ? "breakdownByCost" : "breakdownByTokens")}
      actions={
        <SegmentedControl
          size="xs"
          value={current}
          onChange={(v) => setGroup(v as Group)}
          aria-label={t("groupBy")}
          data={groups.map((g) => ({ value: g, label: t(`group.${g}`) }))}
        />
      }
    >
      {rows.length === 0 ? (
        <Empty>{t("nothing")}</Empty>
      ) : (
        <table className="w-full text-start text-sm">
          <thead className="text-xs text-muted">
            <tr>
              <th className="py-1 font-medium">{t(`group.${current}`)}</th>
              <th className="py-1 text-end font-medium">{t("callsHeader")}</th>
              <th className="py-1 text-end font-medium">{t("tokens")}</th>
              <th className="py-1 text-end font-medium">{t("cost")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const share = measure(r) / total;
              return (
                <tr key={r.key ?? "none"} className="border-t border-line">
                  <td className="py-2 pe-3">
                    <div className="flex min-w-0 flex-col gap-1">
                      <span className="truncate">{r.label ?? t("unknown")}</span>
                      <span className="h-1 rounded-full bg-surface" aria-hidden="true">
                        <span
                          className="block h-1 rounded-full bg-accent"
                          style={{ width: `${Math.max(1, share * 100)}%` }}
                        />
                      </span>
                    </div>
                  </td>
                  <td className="py-2 text-end tabular-nums">{num(r.calls)}</td>
                  <td className="py-2 text-end tabular-nums">{num(r.tokens)}</td>
                  <td className="py-2 text-end tabular-nums">
                    {money(r.cost_micros)}
                    {r.unpriced_calls > 0 && <span className="text-muted"> *</span>}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {rows.some((r) => r.unpriced_calls > 0) && (
        <p className="m-0 text-xs text-muted">{t("unpricedStar")}</p>
      )}
    </Card>
  );
}
