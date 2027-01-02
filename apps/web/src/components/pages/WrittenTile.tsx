"use client";

import { ActionIcon, Button, Chip, Input, SegmentedControl, Textarea, TextInput } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useState } from "react";
import {
  draftOfKept,
  FIRST_KEPT,
  KEPT_ASKS,
  KEPT_HOURS,
  keptOf,
  standingOf,
  type KeptDraft,
  type KeptText,
} from "@bragnan/client/kept";
import { formatMoney } from "@bragnan/client/money";
import type { TileConfig } from "@bragnan/client/pages";
import { useAutomations, useBudgets, useRunAutomation, useSetAutomationPaused } from "@/lib/api";
import { useKeptText, useSaveKeptText } from "@/lib/kept";
import type { PageTile } from "@/lib/pages";
import { WEEKDAYS } from "@/lib/schedule";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useTimeZone } from "@/lib/zoned";
import { AnswerValues } from "../answer/context";
import { TimeField } from "../DateField";
import { DisabledReason, Explained } from "../Explain";
import { Markdown } from "../Markdown";
import { Notice } from "../Notice";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { Failed } from "./parts";
import { TileSkeleton } from "./Waiting";

/** A text that Bragnan writes again as often as its owner says, or what another automation of theirs last answered (ADR-0307). */
export function WrittenTile({ id }: { id: string }) {
  const t = useTranslations("pages.written");
  const read = useKeptText(id);
  if (read.isError && !read.data) {
    const status = read.error instanceof ApiError ? read.error.status : 0;
    if (status === 404 || status === 403)
      return <p className="m-0 text-sm text-muted">{t(status === 404 ? "others" : "off")}</p>;
    return <Failed error={read.error} />;
  }
  if (!read.data) return <TileSkeleton kind="written" />;
  const { text, currency } = read.data;
  return (
    <div className="flex flex-col gap-2">
      {text.last ? (
        // What lives in it is read through the request it is the answer of (ADR-0138).
        <AnswerValues id={text.last.run_id} asking={false} written over>
          <Markdown views source={text.last.text} className="answer-text" />
        </AnswerValues>
      ) : (
        text.writing && <p className="m-0 text-sm text-muted">{t("first")}</p>
      )}
      <Standing text={text} />
      <Foot text={text} currency={currency} />
    </div>
  );
}

/** Why nothing new comes, and what can be done about it. */
function Standing({ text }: { text: KeptText }) {
  const t = useTranslations("pages.written");
  const why = useTranslations("automations.history");
  const tips = useTranslations("tips.pages");
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const pause = useSetAutomationPaused();
  const standing = standingOf(text);
  const see = (
    <Button
      size="compact-sm"
      variant="light"
      onClick={() => go({ panel: "automations", automation: text.automation_id })}
    >
      {t("see")}
    </Button>
  );
  if (standing === "paused" || standing === "gave_up")
    return (
      <Notice tone="warn">
        <div className="flex flex-col items-start gap-2">
          {t(standing === "paused" ? "paused" : "gaveUp")}
          <div className="flex flex-wrap gap-2">
            <Explained info={tips("writeAgain")}>
              <Button
                size="compact-sm"
                variant="light"
                loading={pause.isPending}
                onClick={() =>
                  pause.mutate({ id: text.automation_id, paused: false }, { onError: notify.error })
                }
              >
                {t("goOn")}
              </Button>
            </Explained>
            {standing === "gave_up" && see}
          </div>
        </div>
      </Notice>
    );
  if (standing === "spent") return <Notice tone="warn">{t("spentAll")}</Notice>;
  if (standing !== "failed") return null;
  const code = `errors.${text.failed}`;
  return (
    <Notice role="alert">
      <div className="flex flex-col items-start gap-2">
        {t("failed", { why: why.has(code) ? why(code) : why("errors.failed") })}
        {see}
      </div>
    </Notice>
  );
}

/** When it was written, when it will be again, what it cost, and the button that does it now. */
function Foot({ text, currency }: { text: KeptText; currency: string }) {
  const t = useTranslations("pages.written");
  const tips = useTranslations("tips.pages");
  const format = useFormatter();
  const ago = useRelativeTime();
  const tz = useTimeZone();
  const now = useNow({ updateInterval: 60_000 });
  const notify = useNotify();
  const run = useRunAutomation();
  const soon = text.next_at ? Date.parse(text.next_at) - now.getTime() < 20 * 3_600_000 : false;
  const says = [
    text.writing && text.last ? t("writing") : text.last && t("written", { ago: ago(text.last.at) }),
    text.state === "on" &&
      !text.writing &&
      text.next_at &&
      t("next", {
        when: format.dateTime(new Date(text.next_at), {
          ...(soon ? {} : { weekday: "short", day: "numeric", month: "short" }),
          hour: "numeric",
          minute: "2-digit",
          timeZone: tz,
        }),
      }),
    text.monthly_budget_micros != null &&
      t("cost", {
        spent: formatMoney(format, text.spent_micros, currency),
        cap: formatMoney(format, text.monthly_budget_micros, currency),
      }),
  ].filter(Boolean);
  const reason = text.writing
    ? t("alreadyWriting")
    : text.state === "spent"
      ? t("spentAll")
      : text.state !== "on"
        ? t("paused")
        : null;
  return (
    <div className="flex items-end justify-between gap-2">
      <p className="m-0 text-xs text-muted">{says.join(" · ")}</p>
      <DisabledReason info={tips("writeNow")} reason={reason}>
        <ActionIcon
          variant="subtle"
          size="sm"
          className="shrink-0"
          aria-label={t("now")}
          loading={run.isPending}
          disabled={reason !== null}
          onClick={() => run.mutate(text.automation_id, { onError: notify.error })}
        >
          <IconRefresh size={16} aria-hidden="true" />
        </ActionIcon>
      </DisabledReason>
    </div>
  );
}

/** What the form of this widget holds: a new text, the one that is there, or another automation. */
export function useWritten(tile: PageTile | undefined, config: TileConfig) {
  const there = useKeptText(tile?.kind === "written" ? config.automation_id : undefined);
  const save = useSaveKeptText();
  const [typed, setTyped] = useState<KeptDraft>();
  const [chosen, setChosen] = useState<boolean>();
  /** Made, when the widget could not be added after it: asked again, it is not made twice. */
  const [made, setMade] = useState<string>();
  const text = there.data?.text;
  const own = text?.own === true;
  const draft = typed ?? (text && own ? draftOfKept(text) : FIRST_KEPT);
  const mine = !own && (chosen ?? tile !== undefined);
  return {
    draft,
    own,
    mine,
    setDraft: setTyped,
    setMine: setChosen,
    waiting: there.isLoading,
    /** Somebody else's: its title and its colour are all that can be changed here. */
    others: there.error instanceof ApiError && there.error.status === 404,
    error: save.error,
    saving: save.isPending,
    /** Writes it down, and gives the automation that the widget shows. */
    save: async (name: string) => {
      const saved = await save.mutateAsync({
        id: own ? text.automation_id : made,
        body: keptOf(draft, name),
      });
      setMade(saved.text.automation_id);
      return saved.text.automation_id;
    },
  };
}

/** What to write, how often and the most it may cost; or another automation, whose last answer is shown. `own`: it is there
 *  already, and is changed here. */
export function WrittenFields({
  draft,
  own,
  mine,
  config,
  errors,
  onDraft,
  onMine,
  onConfig,
}: {
  draft: KeptDraft;
  own: boolean;
  mine: boolean;
  config: TileConfig;
  errors: Record<string, string>;
  onDraft: (draft: KeptDraft) => void;
  onMine: (mine: boolean) => void;
  onConfig: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.written");
  return (
    <>
      {!own && (
        <SegmentedControl
          fullWidth
          aria-label={t("source")}
          value={mine ? "mine" : "new"}
          data={[
            { value: "new", label: t("new") },
            { value: "mine", label: t("mine") },
          ]}
          onChange={(v) => onMine(v === "mine")}
        />
      )}
      {mine ? (
        <Mine config={config} error={errors.automation_id} onChange={onConfig} />
      ) : (
        <Draft draft={draft} errors={errors} onChange={onDraft} />
      )}
    </>
  );
}

function Draft({
  draft,
  errors,
  onChange,
}: {
  draft: KeptDraft;
  errors: Record<string, string>;
  onChange: (draft: KeptDraft) => void;
}) {
  const t = useTranslations("pages.written");
  const tc = useTranslations();
  const budgets = useBudgets();
  return (
    <>
      <Textarea
        data-autofocus
        label={t("asks")}
        description={t("asksAbout")}
        placeholder={t("asksExample")}
        autosize
        minRows={3}
        maxRows={10}
        maxLength={KEPT_ASKS}
        value={draft.asks}
        error={errors.asks}
        onChange={(e) => onChange({ ...draft, asks: e.currentTarget.value })}
      />
      <Select
        label={t("every")}
        allowDeselect={false}
        value={draft.every}
        error={errors.hours}
        data={[
          { value: "days", label: t("everyDays") },
          ...KEPT_HOURS.map((hours) => ({ value: String(hours), label: t("everyHours", { hours }) })),
        ]}
        onChange={(every) => every && onChange({ ...draft, every })}
      />
      {draft.every === "days" && (
        <div className="flex flex-wrap items-start gap-x-6 gap-y-3">
          <TimeField
            label={t("time")}
            value={draft.time}
            error={errors.time}
            className="w-40"
            onChange={(time) => onChange({ ...draft, time })}
          />
          <Input.Wrapper label={t("days")} labelElement="div" error={errors.days}>
            <Chip.Group
              multiple
              value={draft.days}
              onChange={(days) => onChange({ ...draft, days: days as KeptDraft["days"] })}
            >
              <div className="my-1 flex flex-wrap gap-2" role="group" aria-label={t("days")}>
                {WEEKDAYS.map((d) => (
                  <Chip key={d} value={d} size="xs" color="accent">
                    {tc(`automations.weekdays.${d}`)}
                  </Chip>
                ))}
              </div>
            </Chip.Group>
          </Input.Wrapper>
        </div>
      )}
      <TextInput
        label={t("cap")}
        description={t("capAbout")}
        inputMode="decimal"
        rightSection={<span className="pe-3 text-xs text-muted">{budgets.data?.currency}</span>}
        rightSectionWidth="auto"
        rightSectionPointerEvents="none"
        value={draft.cap}
        error={errors.monthly_budget_micros}
        onChange={(e) => onChange({ ...draft, cap: e.currentTarget.value })}
      />
      <p className="m-0 text-xs text-muted">{t("rules")}</p>
    </>
  );
}

function Mine({
  config,
  error,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.written");
  const go = useUi((s) => s.go);
  const all = useAutomations();
  return (
    <Select
      label={t("which")}
      description={t("whichAbout")}
      placeholder={t("whichChoose")}
      nothingFoundMessage={t("whichNone")}
      allowDeselect={false}
      searching={all.isPending}
      value={config.automation_id ?? null}
      error={error}
      data={(all.data ?? [])
        .filter((a) => a.action === "agent_run")
        .map((a) => ({
          value: a.id,
          label: a.name,
          hint: String((a.action_config as { prompt?: string }).prompt ?? "").slice(0, 120) || undefined,
        }))}
      actions={[{ label: t("automations"), run: () => go({ panel: "automations" }) }]}
      onChange={(id) => onChange(id ? { automation_id: id } : {})}
    />
  );
}
