"use client";

import { Button, Checkbox, Progress, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronRight, IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, GuideLink, InfoBadge, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { Select } from "@/components/Select";
import { useCan } from "@/lib/access";
import { type Robot, useRobots, useStartRobot } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { ROBOT_MINUTES, ROBOT_TASKS, USUAL_MINUTES } from "@/lib/robots";
import { useRelativeTime } from "@/lib/time";
import { isWorking } from "@/lib/training";
import { Card, Empty, ListSkeleton } from "../ui";
import { Missing } from "./Missing";

/** Robots that learn in a simulation (ADR-0114, level 3). */
export function Robots({ onOpen }: { onOpen: (id: string) => void }) {
  const t = useTranslations("robots");
  const tc = useTranslations();
  const allowed = useCan("workshop");
  const all = useRobots();
  const [adding, setAdding] = useState(false);
  const missing = all.data?.missing;
  const reason = !allowed
    ? tc("errors.forbidden")
    : !all.data
      ? t("looking")
      : missing
        ? t(missing === "workshop" ? "missing.workshop.title" : "missing.kit.title")
        : all.data.robots.some(isWorking)
          ? t("oneAtATime")
          : null;

  return (
    <Card
      id="robots"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={reason}>
          <Button
            size="compact-sm"
            variant="default"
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
          title={t(missing === "workshop" ? "missing.workshop.title" : "missing.kit.title")}
          how={t(missing === "workshop" ? "missing.workshop.how" : "missing.kit.how")}
          note={t("missing.note")}
        />
      )}
      {all.isPending ? (
        <ListSkeleton rows={1} />
      ) : all.isError ? (
        <Alert color="red">{errorMessage(all.error, tc)}</Alert>
      ) : all.data.robots.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {all.data.robots.map((x) => (
            <Row key={x.id} robot={x} onOpen={() => onOpen(x.id)} />
          ))}
        </ul>
      )}
      <p className="m-0 text-xs text-muted">{t("honest")}</p>
      <GuideLink page="docs/guide/training#have-a-robot-learn" />
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("new")}>
        {adding && (
          <Form
            onClose={() => setAdding(false)}
            onStarted={(id) => {
              setAdding(false);
              onOpen(id);
            }}
          />
        )}
      </FormModal>
    </Card>
  );
}

function Row({ robot: x, onOpen }: { robot: Robot; onOpen: () => void }) {
  const t = useTranslations("robots");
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
            {t(`tasks.${x.task}.name`)} · {when(x.created_at)}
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
        <RobotState robot={x} />
        <IconChevronRight size={16} aria-hidden="true" className="shrink-0 text-muted" />
      </button>
    </li>
  );
}

const COLORS = { yes: "green", unsure: "yellow", no: "red" } as const;

/** Where it stands, or what it is worth. */
export function RobotState({ robot: x }: { robot: Robot }) {
  const t = useTranslations("robots");
  const better = x.status === "ready" ? x.report?.better : undefined;
  return (
    <InfoBadge
      variant="light"
      className="shrink-0"
      color={better ? COLORS[better] : x.status === "failed" ? "red" : "gray"}
      info={better ? t(`better.${better}.info`) : t(`statusInfo.${x.status}`)}
    >
      {better ? t(`better.${better}.short`) : t(`status.${x.status}`)}
    </InfoBadge>
  );
}

function Form({ onClose, onStarted }: { onClose: () => void; onStarted: (id: string) => void }) {
  const t = useTranslations("robots");
  const tc = useTranslations();
  const start = useStartRobot();
  const [task, setTask] = useState<Robot["task"]>("balance");
  const [minutes, setMinutes] = useState<number>(USUAL_MINUTES);
  const [varied, setVaried] = useState(false);
  const [name, setName] = useState("");
  const suggested = t(`tasks.${task}.name`);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        start.mutate(
          { name: name.trim() || suggested, task, minutes, varied },
          { onSuccess: (x) => onStarted(x.id) },
        );
      }}
    >
      <Select
        required
        allowDeselect={false}
        label={t("form.task")}
        description={t(`tasks.${task}.about`)}
        data={ROBOT_TASKS.map((x) => ({
          value: x,
          label: t(`tasks.${x}.name`),
          hint: t(`tasks.${x}.level`),
        }))}
        value={task}
        onChange={(v) => v && setTask(v as Robot["task"])}
      />
      <Select
        required
        allowDeselect={false}
        label={t("form.minutes")}
        description={t("form.minutesHelp")}
        data={ROBOT_MINUTES.map((n) => ({ value: String(n), label: t("form.count", { count: n }) }))}
        value={String(minutes)}
        onChange={(v) => v && setMinutes(Number(v))}
      />
      <Checkbox
        label={t("form.varied")}
        description={t("form.variedHelp")}
        checked={varied}
        onChange={(e) => setVaried(e.currentTarget.checked)}
      />
      <TextInput
        maxLength={120}
        label={t("form.name")}
        placeholder={suggested}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      {start.isError && <Alert color="red">{errorMessage(start.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={start.isPending}>{t("form.start")}</SubmitButton>
      </FormActions>
    </form>
  );
}
