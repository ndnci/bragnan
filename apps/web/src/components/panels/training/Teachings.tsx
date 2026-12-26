"use client";

import { Button, NumberInput, Textarea, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronRight, IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, GuideLink, InfoBadge, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { useCan } from "@/lib/access";
import { type Teaching, useStartTeaching, useTeachings } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { EXAMPLES, isBusy, TASK_LENGTH } from "@/lib/teaching";
import { useRelativeTime } from "@/lib/time";
import { Card, Empty, ListSkeleton } from "../ui";

/** Small models taught one task with examples (ADR-0114, level 2). */
export function Teachings({ onOpen }: { onOpen: (id: string) => void }) {
  const t = useTranslations("teaching");
  const tc = useTranslations();
  const allowed = useCan("own_models");
  const admin = useCan("connections");
  const openSettings = useUi((s) => s.openSettings);
  const all = useTeachings();
  const [adding, setAdding] = useState(false);
  const data = all.data;
  const none = data?.services.length === 0;
  const reason = !allowed
    ? tc("errors.forbidden")
    : !data
      ? t("looking")
      : data.teachings.some(isBusy)
        ? t("oneAtATime")
        : null;

  return (
    <Card
      id="teaching"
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
      {allowed && none && (
        <Alert color="yellow" title={t("noService.title")}>
          <div className="flex flex-col items-start gap-2 text-xs">
            {admin ? t("noService.admin") : t("noService.member")}
            {admin && (
              <Button size="compact-sm" onClick={() => openSettings("services")}>
                {t("noService.open")}
              </Button>
            )}
          </div>
        </Alert>
      )}
      {all.isPending ? (
        <ListSkeleton rows={1} />
      ) : all.isError ? (
        <Alert color="red">{errorMessage(all.error, tc)}</Alert>
      ) : all.data.teachings.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {all.data.teachings.map((x) => (
            <Row key={x.id} teaching={x} onOpen={() => onOpen(x.id)} />
          ))}
        </ul>
      )}
      <GuideLink page="docs/guide/training#teach-a-small-model-a-task" />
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

function Row({ teaching: x, onOpen }: { teaching: Teaching; onOpen: () => void }) {
  const t = useTranslations("teaching");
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
            {t("examples.count", { count: x.kept })} · {when(x.created_at)}
          </span>
        </span>
        <TeachingState teaching={x} />
        <IconChevronRight size={16} aria-hidden="true" className="shrink-0 text-muted" />
      </button>
    </li>
  );
}

const COLORS: Partial<Record<Teaching["status"], string>> = {
  review: "yellow",
  ready: "green",
  failed: "red",
};

export function TeachingState({ teaching: x }: { teaching: Teaching }) {
  const t = useTranslations("teaching");
  return (
    <InfoBadge
      variant="light"
      className="shrink-0"
      color={COLORS[x.status] ?? "gray"}
      info={t(`statusInfo.${x.status}`)}
    >
      {t(`status.${x.status}`)}
    </InfoBadge>
  );
}

function Form({ onClose, onStarted }: { onClose: () => void; onStarted: (id: string) => void }) {
  const t = useTranslations("teaching");
  const tc = useTranslations();
  const start = useStartTeaching();
  const [name, setName] = useState("");
  const [task, setTask] = useState("");
  const [examples, setExamples] = useState<number | string>(EXAMPLES.usual);
  const missing = !task.trim() ? t("form.needsTask") : !name.trim() ? t("form.needsName") : null;
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        start.mutate(
          { name: name.trim(), task: task.trim(), examples: Number(examples) || EXAMPLES.usual },
          { onSuccess: (x) => onStarted(x.id) },
        );
      }}
    >
      <Textarea
        required
        autosize
        minRows={5}
        maxRows={14}
        maxLength={TASK_LENGTH}
        label={t("form.task")}
        description={t("form.taskHelp")}
        placeholder={t("form.taskExample")}
        value={task}
        onChange={(e) => setTask(e.currentTarget.value)}
      />
      <TextInput
        required
        maxLength={120}
        label={t("form.name")}
        placeholder={t("form.nameExample")}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <NumberInput
        label={t("form.examples")}
        description={t("form.examplesHelp")}
        min={EXAMPLES.min}
        max={EXAMPLES.max}
        allowDecimal={false}
        value={examples}
        onChange={setExamples}
      />
      <p className="m-0 text-xs text-muted">{t("form.next")}</p>
      {start.isError && <Alert color="red">{errorMessage(start.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={start.isPending} disabled={missing !== null} reason={missing ?? undefined}>
          {t("form.start")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
