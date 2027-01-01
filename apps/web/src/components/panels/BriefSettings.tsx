"use client";

import { Button, Checkbox, Chip, Input, Switch, Textarea } from "@mantine/core";
import { IconSend, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useAutomations,
  useBrief,
  useMailAccounts,
  useRemoveBrief,
  useRunAutomation,
  useSetAutomationPaused,
  useSetBrief,
  type MorningBrief,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { WEEKDAYS, type Weekday } from "@/lib/schedule";
import { useUi } from "@/lib/store";
import { Select } from "../Select";
import { TimeField } from "../DateField";
import { DisabledReason, InfoBadge } from "../Explain";
import { BriefProposal } from "./automations/InBrief";
import { PastLimits } from "./automations/PastLimits";
import { SpacesInBrief, spacesOf } from "./automations/SpacesInBrief";
import { Card, PanelSkeleton, useNotify } from "./ui";

const SOURCES = ["calendar", "tasks", "reminders", "mail", "inbox"] as const;
type Source = (typeof SOURCES)[number];

/** How far around its time the brief takes what the other automations ask (ADR-0250). */
const GATHERS = ["chosen", "same_time", "one_hour", "two_hours", "three_hours"] as const;
type Gathers = MorningBrief["gathers"];

/** What a first brief looks like, before the person changes it. */
const FIRST = {
  time: "07:30",
  days: ["MO", "TU", "WE", "TH", "FR"] as Weekday[],
  reads: ["calendar", "tasks", "reminders", "inbox"] as Source[],
  words: "",
};

/**
 * The morning brief (ADR-0159): when it comes, what it reads, and one thing more in the person's own
 * words. Nothing is sent before they turn it on.
 */
export function BriefSettings({ onClose }: { onClose?: () => void }) {
  const brief = useBrief();
  const mail = useMailAccounts();
  if (!brief.data || mail.isPending) return <PanelSkeleton rows={2} />;
  const b = brief.data.brief ?? null;
  return (
    <BriefForm
      key={
        b
          ? `${b.automation_id}-${b.time}-${b.days}-${b.reads}-${b.words}-${b.past_limits}-${b.gathers}-${b.spaces}-${b.space_ids}`
          : "none"
      }
      brief={b}
      hasMail={!!mail.data?.length}
      onClose={onClose}
    />
  );
}

function BriefForm({
  brief,
  hasMail,
  onClose,
}: {
  brief: MorningBrief | null;
  hasMail: boolean;
  /** Among the automations: back to their list. */
  onClose?: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("brief");
  const tc = useTranslations();
  const format = useFormatter();
  const notify = useNotify();
  const save = useSetBrief();
  const remove = useRemoveBrief();
  const paused = useSetAutomationPaused();
  const run = useRunAutomation();
  const go = useUi((s) => s.go);
  const [time, setTime] = useState(brief?.time ?? FIRST.time);
  const [days, setDays] = useState<Weekday[]>(brief?.days ?? FIRST.days);
  const [reads, setReads] = useState<Source[]>(
    brief?.reads ?? (hasMail ? [...FIRST.reads, "mail"] : FIRST.reads),
  );
  const [words, setWords] = useState(brief?.words ?? FIRST.words);
  const [pastLimits, setPastLimits] = useState(brief?.past_limits ?? true);
  const [gathers, setGathers] = useState<Gathers>(brief?.gathers ?? "chosen");
  const [spaces, setSpaces] = useState(spacesOf(brief));
  const told = useAutomations().data?.filter((a) => a.in_brief === "told") ?? [];
  const errors = fieldErrors(save.error, tc);
  const state = brief ? (brief.on ? "on" : "paused") : "off";
  const next =
    brief?.on && brief.next_at
      ? t("next", {
          when: format.dateTime(new Date(brief.next_at), {
            dateStyle: "full",
            timeStyle: "short",
            timeZone: brief.timezone,
          }),
        })
      : null;
  const now = next ?? (brief ? t("pausedHint") : t("intro"));

  const submit = () =>
    save.mutate(
      { time, days, reads, words: words.trim() || null, past_limits: pastLimits, gathers, ...spaces },
      { onSuccess: () => notify.saved(brief ? undefined : t("turnedOn")), onError: notify.error },
    );

  return (
    <Card
      id="morning-brief"
      title={t("title")}
      intro={t("intro")}
      actions={
        <InfoBadge
          info={now}
          variant="light"
          color={state === "on" ? "green" : state === "paused" ? "yellow" : "gray"}
        >
          {t(`state.${state}`)}
        </InfoBadge>
      }
    >
      {brief && (
        <Switch
          color="accent"
          label={t("send")}
          description={now}
          checked={brief.on}
          disabled={paused.isPending}
          onChange={() =>
            paused.mutate({ id: brief.automation_id, paused: brief.on }, { onError: notify.error })
          }
        />
      )}
      <TimeField
        label={t("time")}
        description={t("timeHint")}
        value={time}
        onChange={setTime}
        error={errors.time}
        className="max-w-[220px]"
      />
      <Input.Wrapper label={t("days")} labelElement="div" error={errors.days}>
        <Chip.Group multiple value={days} onChange={(v) => setDays(v as Weekday[])}>
          <div className="my-1 flex flex-wrap gap-2" role="group" aria-label={t("days")}>
            {WEEKDAYS.map((d) => (
              <Chip key={d} value={d} size="xs" color="accent">
                {tc(`automations.weekdays.${d}`)}
              </Chip>
            ))}
          </div>
        </Chip.Group>
      </Input.Wrapper>
      <Checkbox.Group
        label={t("reads")}
        description={t("readsHint")}
        value={reads}
        onChange={(v) => setReads(v as Source[])}
        error={errors.reads}
      >
        <div className="mt-2 grid gap-3 sm:grid-cols-2">
          {SOURCES.map((s) => (
            <Checkbox
              key={s}
              value={s}
              color="accent"
              label={t(`sources.${s}.name`)}
              description={s === "mail" && !hasMail ? t("noMail") : t(`sources.${s}.about`)}
              disabled={s === "mail" && !hasMail && !reads.includes("mail")}
              data-reason-shown
            />
          ))}
        </div>
      </Checkbox.Group>
      <Textarea
        label={t("words")}
        description={t("wordsHint")}
        placeholder={t("wordsExample")}
        autosize
        minRows={2}
        maxLength={500}
        value={words}
        onChange={(e) => setWords(e.currentTarget.value)}
        error={errors.words}
      />
      {brief?.on && gathers === brief.gathers && <BriefProposal />}
      <Select
        label={t("gathers.label")}
        description={t("gathers.hint")}
        data={GATHERS.map((g) => ({
          value: g,
          label: t(`gathers.${g}.name`),
          hint: t(`gathers.${g}.about`),
        }))}
        value={gathers}
        allowDeselect={false}
        onChange={(v) => v && setGathers(v as Gathers)}
      />
      {told.length > 0 && (
        <p className="words m-0 text-xs text-muted" data-testid="told-in-brief">
          {t("gathers.now", { names: format.list(told.map((a) => a.name)) })}
        </p>
      )}
      <SpacesInBrief
        brief={brief}
        gathers={gathers}
        value={spaces}
        onChange={setSpaces}
        error={errors.space_ids}
      />
      <PastLimits on={pastLimits} onChange={setPastLimits} />
      <p className="m-0 text-xs text-muted">{t("cost")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <Button loading={save.isPending} onClick={submit}>
          {brief ? tc("common.save") : t("turnOn")}
        </Button>
        {brief && (
          <>
            <DisabledReason info={tips("briefNow")} reason={brief.on ? null : t("pausedHint")}>
              <Button
                variant="default"
                leftSection={<IconSend size={14} aria-hidden="true" />}
                loading={run.isPending}
                disabled={!brief.on}
                onClick={() =>
                  run.mutate(brief.automation_id, {
                    onSuccess: () => notify.saved(t("sentNow")),
                    onError: notify.error,
                  })
                }
              >
                {t("sendNow")}
              </Button>
            </DisabledReason>
            <Button
              variant="default"
              onClick={onClose ?? (() => go({ panel: "automations", automation: brief.automation_id }))}
            >
              {onClose ? tc("common.back") : t("history")}
            </Button>
            <Button
              variant="subtle"
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              loading={remove.isPending}
              onClick={async () => {
                if (!(await confirmAction({ message: t("removeConfirm"), confirmLabel: t("remove") })))
                  return;
                remove.mutate(undefined, { onError: notify.error });
              }}
            >
              {t("remove")}
            </Button>
          </>
        )}
      </div>
    </Card>
  );
}
