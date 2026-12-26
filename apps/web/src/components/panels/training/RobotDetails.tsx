"use client";

import { Button, Progress } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconArrowLeft, IconDownload, IconFile, IconPlayerStop } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import {
  fileContentUrl,
  type Robot,
  type RobotReport,
  useDeleteRobot,
  useRenameRobot,
  useRobot,
  useStopRobot,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { drawnCurve } from "@/lib/robots";
import { useUi } from "@/lib/store";
import { isWorking } from "@/lib/training";
import { useSure } from "@/lib/useSure";
import { SceneView } from "../../scene/SceneView";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { DeleteCard, RenameCard } from "./OneCards";
import { RobotState } from "./Robots";

const COLORS = { yes: "green", unsure: "yellow", no: "red" } as const;
const HOLDS = { yes: "green", partly: "yellow", no: "red" } as const;

/** One robot: how it learns, what it is worth, and one of its tries. */
export function RobotDetails({ id, onBack }: { id: string; onBack: () => void }) {
  const t = useTranslations("training");
  const tc = useTranslations();
  const one = useRobot(id);
  return (
    <div className="flex flex-col gap-4">
      <Button
        variant="subtle"
        size="compact-sm"
        className="self-start"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onBack}
      >
        {t("all")}
      </Button>
      {one.isPending ? (
        <PanelSkeleton />
      ) : one.isError ? (
        <Alert color="red">{errorMessage(one.error, tc)}</Alert>
      ) : (
        <Details key={id} robot={one.data} onDeleted={onBack} />
      )}
    </div>
  );
}

function Details({ robot: x, onDeleted }: { robot: Robot; onDeleted: () => void }) {
  const t = useTranslations("robots");
  const notify = useNotify();
  const sure = useSure();
  const stop = useStopRobot();
  const rename = useRenameRobot();
  const remove = useDeleteRobot();
  const working = isWorking(x);
  return (
    <>
      <Card
        id="robot-one"
        title={x.name}
        intro={t(`tasks.${x.task}.about`)}
        actions={
          <>
            <RobotState robot={x} />
            {working && (
              <Button
                size="compact-sm"
                variant="default"
                loading={stop.isPending}
                leftSection={<IconPlayerStop size={14} aria-hidden="true" />}
                onClick={() =>
                  void sure("training", { name: x.name }, () => stop.mutate(x.id, { onError: notify.error }))
                }
              >
                {t("stop")}
              </Button>
            )}
          </>
        }
      >
        {working && (
          <div role="status">
            <Progress
              animated
              value={x.parts ? Math.max(4, (100 * x.part) / x.parts) : 4}
              aria-hidden="true"
            />
            <p className="m-0 mt-2 text-xs text-muted">
              {x.parts
                ? t("step", { part: x.part, parts: x.parts, count: x.minutes })
                : t("statusInfo.queued")}{" "}
              {t("leave")}
            </p>
          </div>
        )}
        {x.status === "failed" && (
          <Alert color="red" title={t("status.failed")}>
            <span className="text-xs">
              {x.error && t.has(`reasons.${x.error}`) ? t(`reasons.${x.error}`) : t("reasons.crashed")}
            </span>
          </Alert>
        )}
        {x.status === "stopped" && <Empty>{t("statusInfo.stopped")}</Empty>}
        {x.varied && <p className="m-0 text-xs text-muted">{t("variedSaid")}</p>}
      </Card>

      {x.report && <Watch robot={x} />}
      {x.report && <Worth report={x.report} />}
      {x.curve.length > 1 && <Curve robot={x} />}

      <RenameCard
        id="robot-rename"
        name={x.name}
        loading={rename.isPending}
        onRename={(name, then) => rename.mutate({ id: x.id, name }, then)}
      />
      <DeleteCard
        id="robot-delete"
        title={t("delete.title")}
        intro={t("delete.intro")}
        confirm={t("delete.confirm", { name: x.name })}
        label={t("delete.do")}
        loading={remove.isPending}
        onDelete={(then) => remove.mutate(x.id, { ...then, onSuccess: onDeleted })}
      />
    </>
  );
}

/** One of its tries, an ordinary one, to play back. */
function Watch({ robot: x }: { robot: Robot }) {
  const t = useTranslations("robots");
  const openFile = useUi((s) => s.openFile);
  return (
    <Card id="robot-watch" title={t("watch.title")} intro={t("watch.intro")}>
      {x.scene_file_id ? (
        <SceneView file={x.scene_file_id} label={x.name} />
      ) : (
        <Empty>{t("watch.gone")}</Empty>
      )}
      <div className="flex flex-wrap items-center gap-2">
        {x.scene_file_id && (
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconFile size={14} aria-hidden="true" />}
            onClick={() => openFile(x.scene_file_id!)}
          >
            {t("watch.open")}
          </Button>
        )}
        {x.policy_file_id && (
          <Button
            component="a"
            href={fileContentUrl(x.policy_file_id, { download: true })}
            size="compact-sm"
            variant="default"
            leftSection={<IconDownload size={14} aria-hidden="true" />}
          >
            {t("watch.learned")}
          </Button>
        )}
      </div>
      {x.policy_file_id && <p className="m-0 text-xs text-muted">{t("watch.learnedInfo")}</p>}
    </Card>
  );
}

function useWritten() {
  const format = useFormatter();
  return {
    metres: (v: number) => format.number(v, { style: "unit", unit: "meter", maximumFractionDigits: 1 }),
    seconds: (v: number) => format.number(v, { style: "unit", unit: "second", maximumFractionDigits: 1 }),
  };
}

/** What it is worth, in tries it never made. */
function Worth({ report: r }: { report: RobotReport }) {
  const t = useTranslations("robots");
  const write = useWritten();
  const rows = [
    ["nothing", r.nothing],
    ["trained", r.trained],
    ["changed", r.changed],
  ] as const;
  return (
    <Card id="robot-worth" title={t("worth.title")} intro={t("worth.intro", { count: r.measured })}>
      <Alert color={COLORS[r.better]} title={t(`better.${r.better}.title`)}>
        <span className="text-xs">{t(`better.${r.better}.info`)}</span>
      </Alert>
      {r.better === "yes" && (
        <Alert color={HOLDS[r.holds]} title={t(`holds.${r.holds}.title`)}>
          <span className="text-xs">{t(`holds.${r.holds}.info`)}</span>
        </Alert>
      )}
      <div className="overflow-x-auto">
        <table className="w-full border-collapse text-sm">
          <thead>
            <tr className="text-left text-xs text-muted">
              <th scope="col" className="py-1 pr-3 font-medium">
                {t("worth.robot")}
              </th>
              {r.score === "metres" && (
                <th scope="col" className="py-1 pr-3 text-right font-medium">
                  {t("worth.metres")}
                </th>
              )}
              <th scope="col" className="py-1 pr-3 text-right font-medium">
                {t("worth.seconds")}
              </th>
              <th scope="col" className="py-1 text-right font-medium">
                {t("worth.fell")}
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map(([name, x]) => (
              <tr key={name} className="border-t border-line align-top">
                <th scope="row" className="py-2 pr-3 text-left font-normal">
                  {t(`worth.${name}`)}
                </th>
                {r.score === "metres" && (
                  <td className="py-2 pr-3 text-right tabular-nums">{write.metres(x.metres)}</td>
                )}
                <td className="py-2 pr-3 text-right tabular-nums">{write.seconds(x.seconds)}</td>
                <td className="py-2 text-right tabular-nums">
                  {t("worth.of", { count: x.fell, all: r.measured })}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="m-0 text-xs text-muted">
        {t("worth.longest", { time: write.seconds(r.longest) })} {t("worth.tries", { count: r.tries })}
      </p>
      <p className="m-0 text-xs text-muted">{t("honest")}</p>
    </Card>
  );
}

/** How well it did as it learned. */
function Curve({ robot: x }: { robot: Robot }) {
  const t = useTranslations("robots");
  const write = useWritten();
  const format = useFormatter();
  const { points, low, high, seconds } = drawnCurve(x.curve);
  if (points.length < 2) return null;
  const value = x.task === "balance" ? write.seconds : write.metres;
  const minutes = format.number(seconds / 60, {
    style: "unit",
    unit: "minute",
    maximumFractionDigits: 1,
  });
  return (
    <Card
      id="robot-curve"
      title={t("curve.title")}
      intro={t(x.task === "balance" ? "curve.seconds" : "curve.metres")}
    >
      <figure className="m-0 max-w-xl">
        <svg
          viewBox="0 0 400 160"
          role="img"
          aria-label={t("curve.label", { low: value(low), high: value(high), time: minutes })}
          className="block w-full rounded-xl border border-line"
        >
          <polyline
            points={points.map(([px, py]) => `${8 + px * 384},${8 + py * 144}`).join(" ")}
            fill="none"
            stroke="var(--accent)"
            strokeWidth={2}
            strokeLinejoin="round"
          />
        </svg>
        <figcaption className="mt-1 flex justify-between text-xs text-muted tabular-nums">
          <span>{t("curve.best", { value: value(high) })}</span>
          <span>{minutes}</span>
        </figcaption>
      </figure>
    </Card>
  );
}
