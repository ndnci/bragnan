"use client";

import { IconArrowRight } from "@tabler/icons-react";
import { Progress } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useFormatter, useTranslations } from "next-intl";
import type { Training, TrainingReport } from "@/lib/api";
import { isShare, MEASURES, placed } from "@/lib/training";
import { Card } from "../ui";

const COLORS = { yes: "green", unsure: "yellow", no: "red" } as const;

/** How the numbers of a report are written. */
function useWritten() {
  const format = useFormatter();
  return {
    share: (v: number) => format.number(v, { style: "percent", maximumFractionDigits: 1 }),
    number: (v: number) => format.number(v, { maximumSignificantDigits: 4 }),
  };
}

/** What the model is worth, measured on rows it never saw: the answer first, then where it comes from. */
export function Report({ job, report: r }: { job: Training["job"]; report: TrainingReport }) {
  const t = useTranslations("training");
  const { share, number } = useWritten();
  const format = useFormatter();
  const write = (name: string, v: number | null | undefined) =>
    typeof v !== "number" ? "–" : isShare(name) ? share(v) : number(v);

  return (
    <>
      <Card id="training-worth" title={t("report.title")} intro={t("report.intro", { count: r.rows.aside })}>
        <Alert color={COLORS[r.better]} title={t(`better.${r.better}.title`)}>
          <span className="text-xs">{t(`better.${r.better}.info`)}</span>
        </Alert>
        {r.notes.map((n) => (
          <Note key={n.code} note={n} />
        ))}
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="text-left text-xs text-muted">
                <th scope="col" className="py-1 pr-3 font-medium">
                  {t("report.measure")}
                </th>
                <th scope="col" className="py-1 pr-3 text-right font-medium">
                  {t("report.model")}
                </th>
                <th scope="col" className="py-1 text-right font-medium">
                  {t("report.guess")}
                </th>
              </tr>
            </thead>
            <tbody>
              {MEASURES[job.goal].map((name) => (
                <tr key={name} className="border-t border-line align-top">
                  <th scope="row" className="py-2 pr-3 text-left font-normal">
                    {t(`measures.${name}.name`)}
                    <span className="block text-xs text-muted">{t(`measures.${name}.about`)}</span>
                  </th>
                  <td className="py-2 pr-3 text-right font-semibold tabular-nums">
                    {write(name, r.measures[name])}
                  </td>
                  <td className="py-2 text-right text-muted tabular-nums">{write(name, r.baseline[name])}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <p className="m-0 text-xs text-muted">
          {t(`report.guessIs.${job.goal}`)}{" "}
          {r.rows.by_time
            ? t("report.byTime", { column: r.rows.by_time })
            : t("report.atRandom", { count: r.rows.learned })}
        </p>
      </Card>

      {r.matters.length > 0 && (
        <Card id="training-matters" title={t("matters.title")} intro={t("matters.intro")}>
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {r.matters.map((m) => (
              <li key={m.name}>
                <span className="mb-1 flex justify-between gap-3 text-xs">
                  <span className="min-w-0 truncate">{m.name}</span>
                  <span className="text-muted tabular-nums">{share(m.share)}</span>
                </span>
                <Progress size="sm" value={m.share * 100} aria-label={m.name} />
              </li>
            ))}
          </ul>
        </Card>
      )}

      {r.confusion && <Confusion confusion={r.confusion} />}
      {!!r.pairs?.length && <Pairs pairs={r.pairs} />}

      <Card id="training-how" title={t("how.title")} intro={t("how.intro")}>
        <ul className="m-0 flex list-none flex-col gap-1 p-0 text-sm">
          {r.tried.map((x) => (
            <li key={x.method} className="flex justify-between gap-3">
              <span>
                {t.has(`methods.${x.method}`) ? t(`methods.${x.method}`) : x.method}
                {x.method === r.method && <strong> · {t("how.kept")}</strong>}
              </span>
              <span className="text-muted tabular-nums">
                {typeof x.score === "number"
                  ? write(job.goal === "category" ? "balanced" : "mean_error", x.score)
                  : t("how.tooSlow")}
              </span>
            </li>
          ))}
        </ul>
        <p className="m-0 text-xs text-muted">
          {t("how.columns", { names: format.list(r.columns.map((c) => c.name)) })}
        </p>
        {r.left_out.length > 0 && (
          <ul
            className="m-0 flex list-none flex-col gap-1 p-0 text-xs text-muted"
            aria-label={t("how.leftOut")}
          >
            {r.left_out.map((c) => (
              <li key={c.name}>
                {t("how.left", {
                  name: c.name,
                  why: t.has(`leftOut.${c.why}`) ? t(`leftOut.${c.why}`) : c.why,
                })}
              </li>
            ))}
          </ul>
        )}
      </Card>
    </>
  );
}

function Note({ note }: { note: TrainingReport["notes"][number] }) {
  const t = useTranslations("training");
  const format = useFormatter();
  if (!t.has(`notes.${note.code}`)) return null;
  return (
    <Alert color="yellow">
      <span className="text-xs">
        {t(`notes.${note.code}`, { count: note.count ?? 0, values: format.list(note.values ?? []) })}
      </span>
    </Alert>
  );
}

/** For each true value, what the model said: right answers are on the diagonal. */
function Confusion({
  confusion: { values, counts },
}: {
  confusion: NonNullable<TrainingReport["confusion"]>;
}) {
  const t = useTranslations("training");
  return (
    <Card id="training-confusion" title={t("confusion.title")} intro={t("confusion.intro")}>
      <div className="overflow-x-auto">
        <table className="border-collapse text-xs tabular-nums">
          <thead>
            <tr>
              <th scope="col" className="p-2 text-left font-medium text-muted">
                {t("confusion.corner")}
              </th>
              {values.map((v) => (
                <th key={v} scope="col" className="max-w-32 truncate p-2 font-medium">
                  {v}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {counts.map((row, i) => {
              const total = row.reduce((a, b) => a + b, 0);
              return (
                <tr key={values[i]}>
                  <th scope="row" className="max-w-40 truncate p-2 text-left font-medium">
                    {values[i]}
                  </th>
                  {row.map((n, j) => (
                    <td
                      key={values[j]}
                      className="border border-line p-2 text-center"
                      style={{
                        background: `color-mix(in srgb, var(${i === j ? "--ok" : "--danger"}) ${Math.round(
                          (total ? n / total : 0) * 45,
                        )}%, transparent)`,
                      }}
                    >
                      {n}
                    </td>
                  ))}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </Card>
  );
}

/** Each point is a row kept aside: on the line, the model said the true value. */
function Pairs({ pairs }: { pairs: NonNullable<TrainingReport["pairs"]> }) {
  const t = useTranslations("training");
  const { number } = useWritten();
  const { points, low, high } = placed(pairs);
  if (points.length === 0) return null;
  const at = (v: number) => 10 + v * 220;
  return (
    <Card id="training-pairs" title={t("pairs.title")} intro={t("pairs.intro")}>
      <figure className="m-0 max-w-sm">
        <svg
          viewBox="0 0 240 240"
          role="img"
          aria-label={t("pairs.label", { count: points.length, low: number(low), high: number(high) })}
          className="block w-full rounded-xl border border-line"
        >
          <line x1={10} y1={230} x2={230} y2={10} stroke="var(--muted)" strokeDasharray="4 4" />
          {points.map(([truth, said], i) => (
            <circle key={i} cx={at(truth)} cy={240 - at(said)} r={3} fill="var(--accent)" fillOpacity={0.6} />
          ))}
        </svg>
        <figcaption className="mt-1 flex justify-between text-xs text-muted tabular-nums">
          <span>{number(low)}</span>
          <span className="flex items-center gap-1">
            {t("pairs.axis")}
            <IconArrowRight size={12} aria-hidden="true" />
          </span>
          <span>{number(high)}</span>
        </figcaption>
      </figure>
    </Card>
  );
}
