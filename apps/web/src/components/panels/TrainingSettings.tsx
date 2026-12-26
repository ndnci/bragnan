"use client";

import { Button, Progress } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronRight, IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCan } from "@/lib/access";
import { type Training, useTrainings } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { usePanelRoute, useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { isWorking } from "@/lib/training";
import { DisabledReason, GuideLink, InfoBadge } from "../Explain";
import { Missing } from "./training/Missing";
import { NewTraining } from "./training/NewTraining";
import { RobotDetails } from "./training/RobotDetails";
import { Robots } from "./training/Robots";
import { TeachingDetails } from "./training/TeachingDetails";
import { Teachings } from "./training/Teachings";
import { TrainingDetails } from "./training/TrainingDetails";
import { Card, Empty, PanelSkeleton } from "./ui";

const MISSING = { workshop: "workshop", kit: "kit", kit_update: "kitUpdate" } as const;
const COLORS = { yes: "green", unsure: "yellow", no: "red" } as const;

/**
 * My Bragnan → Training (ADR-0114): models trained on the person's own tables, small ones taught
 * a task, and robots that learn in a simulation.
 */
export function TrainingSettings() {
  const { view, entry } = usePanelRoute("account");
  const go = useUi((s) => s.go);
  const open = (id?: string) => go({ panel: "account", section: "training", view: id });
  const openIn = (view: "taught" | "robots") => (id: string) =>
    go({ panel: "account", section: "training", view, entry: id });
  if (view === "taught" && entry) return <TeachingDetails id={entry} onBack={() => open()} />;
  if (view === "robots" && entry) return <RobotDetails id={entry} onBack={() => open()} />;
  if (view && view !== "taught" && view !== "robots")
    return <TrainingDetails id={view} onBack={() => open()} />;
  return (
    <div className="flex flex-col gap-4">
      <List onOpen={open} />
      <Teachings onOpen={openIn("taught")} />
      <Robots onOpen={openIn("robots")} />
    </div>
  );
}

function List({ onOpen }: { onOpen: (id: string) => void }) {
  const t = useTranslations("training");
  const tc = useTranslations();
  const allowed = useCan("workshop");
  const all = useTrainings();
  const [adding, setAdding] = useState(false);

  if (all.isPending) return <PanelSkeleton />;
  if (all.isError) return <Alert color="red">{errorMessage(all.error, tc)}</Alert>;
  const { missing, trainings } = all.data;
  const reason = !allowed
    ? tc("errors.forbidden")
    : missing
      ? t(`missing.${MISSING[missing]}.title`)
      : trainings.some(isWorking)
        ? t("oneAtATime")
        : null;

  return (
    <Card
      id="training"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={reason}>
          <Button
            size="compact-sm"
            disabled={reason !== null}
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setAdding(true)}
          >
            {t("new")}
          </Button>
        </DisabledReason>
      }
    >
      {allowed && missing && (
        <Missing
          feature={missing === "workshop" ? "workshop" : "kit"}
          title={t(`missing.${MISSING[missing]}.title`)}
          how={t(`missing.${MISSING[missing]}.how`)}
          note={t("missing.note")}
        />
      )}
      {trainings.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {trainings.map((x) => (
            <Row key={x.id} training={x} onOpen={() => onOpen(x.id)} />
          ))}
        </ul>
      )}
      <p className="m-0 text-xs text-muted">{t("honest")}</p>
      <GuideLink page="docs/guide/training" />
      <NewTraining
        opened={adding}
        onClose={() => setAdding(false)}
        onStarted={(id) => {
          setAdding(false);
          onOpen(id);
        }}
      />
    </Card>
  );
}

function Row({ training: x, onOpen }: { training: Training; onOpen: () => void }) {
  const t = useTranslations("training");
  const when = useRelativeTime();
  return (
    <li>
      <button
        type="button"
        onClick={onOpen}
        className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-transparent px-3 py-2 text-left text-inherit"
      >
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-medium">{x.name}</span>
          <span className="block truncate text-xs text-muted">
            {t("foresees", { target: x.job.target, file: x.file_name })} · {when(x.created_at)}
          </span>
          {isWorking(x) && (
            <Progress
              className="mt-2"
              size="sm"
              animated
              value={x.parts ? Math.max(4, (100 * x.part) / x.parts) : 4}
              aria-label={t("status.training")}
            />
          )}
        </span>
        <State training={x} />
        <IconChevronRight size={16} aria-hidden="true" className="shrink-0 text-muted" />
      </button>
    </li>
  );
}

/** Where it stands, or what the model is worth. */
export function State({ training: x }: { training: Training }) {
  const t = useTranslations("training");
  if (x.status === "ready" && x.report)
    return (
      <InfoBadge
        variant="light"
        className="shrink-0"
        color={COLORS[x.report.better]}
        info={t(`better.${x.report.better}.info`)}
      >
        {t(`better.${x.report.better}.short`)}
      </InfoBadge>
    );
  return (
    <InfoBadge
      variant="light"
      className="shrink-0"
      color={x.status === "failed" ? "red" : "gray"}
      info={t(`statusInfo.${x.status}`)}
    >
      {t(`status.${x.status}`)}
    </InfoBadge>
  );
}
