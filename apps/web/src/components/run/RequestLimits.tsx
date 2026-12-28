"use client";

import { Button, TextInput } from "@mantine/core";
import {
  IconBulb,
  IconCoins,
  IconFlag,
  IconMessageCircle,
  IconPlayerPlay,
  IconRepeat,
  IconSettings,
  IconTelescope,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import {
  useBudgets,
  useConcludeRun,
  useHabits,
  useMe,
  useRunLimits,
  useSetRunLimits,
  type LimitsChange,
} from "@/lib/api";
import { useCan } from "@/lib/access";
import { formatMoney, MICROS, toMicros } from "@bragnan/client/money";
import { DURATIONS, formatMinutes } from "@bragnan/client/requestLimits";
import { longLabel } from "@/lib/longLabel";
import { ownLimit } from "@/lib/requestLimits";
import { isTerminal, LIMIT_REASONS, type RunView } from "@/lib/runStream";
import { useGoOnAlone } from "@/lib/preferences";
import { openGoOnAlone, openRequestLimits } from "@/lib/showCard";
import { DisabledReason, Explained } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { LimitProposal } from "../LimitProposal";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";

/** A budget and a time, in what the person typed and chose. */
export interface GivenLimits {
  budgetMicros: number | null;
  minutes: number | null;
}

/** The currency budgets are counted in on this instance, once known. */
export function useCurrency(): string | null {
  return useBudgets().data?.currency ?? null;
}

/** What one request may spend and how long it may work (ADR-0098), before or after it is sent. */
export function RequestLimitsForm({
  initial,
  busy = false,
  onSubmit,
  onCancel,
}: {
  initial: GivenLimits;
  busy?: boolean;
  onSubmit: (limits: GivenLimits) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("requestLimits");
  const format = useFormatter();
  const currency = useCurrency();
  const [amount, setAmount] = useState(
    initial.budgetMicros === null ? "" : String(initial.budgetMicros / MICROS),
  );
  const [minutes, setMinutes] = useState(initial.minutes === null ? null : String(initial.minutes));
  const [error, setError] = useState<string | null>(null);
  const known = new Set<number>(DURATIONS);
  const times = [
    ...DURATIONS,
    // A time given another way (the API) stays a choice.
    ...(initial.minutes !== null && !known.has(initial.minutes) ? [initial.minutes] : []),
  ].sort((a, b) => a - b);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const typed = amount.trim();
    const micros = typed ? toMicros(typed) : null;
    if (typed && (micros === null || micros <= 0)) {
      setError(t("invalidAmount"));
      return;
    }
    onSubmit({ budgetMicros: micros, minutes: minutes === null ? null : Number(minutes) });
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-3" aria-label={t("title")}>
      <p className="m-0 text-sm text-muted">{t("help")}</p>
      <TextInput
        data-autofocus
        inputMode="decimal"
        label={currency ? t("amountIn", { currency }) : t("amount")}
        description={t("amountHelp")}
        placeholder={t("noBudget")}
        value={amount}
        error={error}
        onChange={(e) => {
          setAmount(e.currentTarget.value);
          setError(null);
        }}
      />
      <Select
        label={t("time")}
        description={t("timeHelp")}
        placeholder={t("noTime")}
        clearable
        value={minutes}
        onChange={setMinutes}
        data={times.map((m) => ({ value: String(m), label: formatMinutes(format, m) }))}
      />
      <FormActions onCancel={onCancel}>
        <Button type="submit" loading={busy}>
          {t("save")}
        </Button>
      </FormActions>
    </form>
  );
}

const atLimitId = (runId: string) => `at-limit-${runId}`;

/** Brings the ways on of a request at a limit into view, for who reads elsewhere in the page. */
export function seeAtLimit(runId: string) {
  const ways = document.getElementById(atLimitId(runId));
  ways?.scrollIntoView({ block: "center" });
  ways?.focus({ preventScroll: true });
}

/**
 * A request that waits at a limit with what it found (ADR-0098): which limit, and the three ways
 * on: more of the instance's limits, a new budget or time, or its conclusion now. When that limit keeps
 * stopping them, a better one is proposed here too (ADR-0223).
 */
export function AtLimit({ runId, view }: { runId: string; view: RunView }) {
  const t = useTranslations("run.atLimit");
  const notify = useNotify();
  const change = useSetRunLimits();
  const conclude = useConcludeRun();
  const tt = useTranslations("settings.tabs");
  /** Whether they set the limits of every request. */
  const sets = useCan("models");
  const [editing, setEditing] = useState(false);
  const [alone] = useGoOnAlone();
  const most = useMe().data?.go_on_alone_most ?? 0;
  const { stopped, limits } = view;
  const waits = view.phase === "paused" && stopped?.limit === true;
  const better = useHabits(waits).data?.proposals.find((p) => p.limit && p.limit.reason === stopped?.reason);
  const reason = LIMIT_REASONS.find((r) => r === stopped?.reason);
  if (!waits || !reason) return null;
  const own = ownLimit(stopped, limits);
  const set = (c: LimitsChange, done?: () => void) =>
    change.mutate({ id: runId, change: c }, { onSuccess: done, onError: notify.error });
  const busy = change.isPending || conclude.isPending;
  return (
    <div
      id={atLimitId(runId)}
      role="group"
      tabIndex={-1}
      aria-label={t("label")}
      data-testid="run-at-limit"
      className="flex w-full shrink-0 flex-col gap-2.5 rounded-2xl border border-line bg-surface px-4 py-3"
    >
      <p className="m-0 flex items-start gap-2 text-sm">
        <IconFlag size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
        <span>{t(`why.${reason}`)}</span>
      </p>
      <div className="flex flex-wrap gap-2">
        {!own && (
          <Explained info={t("info.more")}>
            <Button
              size="compact-sm"
              radius="xl"
              leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
              loading={change.isPending && !editing}
              disabled={busy}
              onClick={() => set({ more: true })}
            >
              {t("more")}
            </Button>
          </Explained>
        )}
        <Explained info={t("info.change")}>
          <Button
            size="compact-sm"
            radius="xl"
            variant={own ? "filled" : "light"}
            leftSection={<IconCoins size={14} aria-hidden="true" />}
            disabled={busy}
            onClick={() => setEditing(true)}
          >
            {t("change")}
          </Button>
        </Explained>
        <Explained info={t("info.conclude")}>
          <Button
            size="compact-sm"
            radius="xl"
            variant="light"
            leftSection={<IconMessageCircle size={14} aria-hidden="true" />}
            loading={conclude.isPending}
            disabled={busy}
            onClick={() => conclude.mutate(runId, { onError: notify.error })}
          >
            {t("conclude")}
          </Button>
        </Explained>
        {!own && sets && (
          <Explained info={t("info.setting")}>
            <Button
              size="compact-sm"
              radius="xl"
              variant="subtle"
              styles={longLabel}
              leftSection={<IconSettings size={14} aria-hidden="true" />}
              onClick={openRequestLimits}
            >
              {t("setting")}
            </Button>
          </Explained>
        )}
        {!own && alone === 0 && most > 0 && (
          <Explained info={t("info.alone", { most })}>
            <Button
              size="compact-sm"
              radius="xl"
              variant="subtle"
              styles={longLabel}
              leftSection={<IconRepeat size={14} aria-hidden="true" />}
              onClick={openGoOnAlone}
            >
              {t("alone")}
            </Button>
          </Explained>
        )}
      </div>
      <p className="m-0 text-[11px] text-muted">
        {t(reason === "cost_unknown" ? "hintCost" : own ? "hintOwn" : "hint")}
        {!own && !sets && ` ${t("hintAdmin", { tab: tt("providers") })}`}
      </p>
      {!own && better && (
        <div className="border-t border-line pt-3">
          <LimitProposal proposal={better} onRaised={() => set({ more: true })} />
        </div>
      )}
      <FormModal opened={editing} onClose={() => setEditing(false)} title={t("change")} size="md">
        <RequestLimitsForm
          initial={{ budgetMicros: limits?.budgetMicros ?? null, minutes: limits?.minutes ?? null }}
          busy={change.isPending}
          onCancel={() => setEditing(false)}
          onSubmit={(l) =>
            set({ budget_micros: l.budgetMicros, time_limit_min: l.minutes }, () => setEditing(false))
          }
        />
      </FormModal>
    </div>
  );
}

/** While it works past a limit by itself: that it did, and how often it still may (ADR-0223). */
export function WentOn({ view }: { view: RunView }) {
  const t = useTranslations("run.atLimit");
  const { limits, phase } = view;
  if (!limits?.wentOn || !limits.wentOnMost || isTerminal(phase) || phase === "paused") return null;
  return (
    <p className="m-0 flex w-full items-start gap-2 text-xs text-muted" data-testid="run-went-on">
      <IconRepeat size={14} className="mt-px shrink-0" aria-hidden="true" />
      <span>{t("wentOn", { count: limits.wentOn, most: limits.wentOnMost })}</span>
    </p>
  );
}

/** What a request in deep research said of its progress, the latest last. */
export function Reports({ view }: { view: RunView }) {
  const t = useTranslations("run.reports");
  const format = useFormatter();
  if (view.reports.length === 0) return null;
  return (
    <section aria-label={t("title")} className="w-full" data-testid="run-reports">
      <h3 className="m-0 mb-1.5 text-xs font-semibold text-muted">{t("title")}</h3>
      <ol className="m-0 flex list-none flex-col gap-1.5 p-0">
        {view.reports.map((r) => (
          <li key={`${r.at}-${r.text}`} className="flex gap-2 text-[13px] leading-snug">
            <time dateTime={r.at} className="shrink-0 text-[11px] text-muted tabular-nums">
              {format.dateTime(new Date(r.at), { timeStyle: "short" })}
            </time>
            <span className="whitespace-pre-wrap [overflow-wrap:anywhere]" dir="auto">
              {r.text}
            </span>
          </li>
        ))}
      </ol>
    </section>
  );
}

/**
 * In the request's details: what it spent and worked against what it was given, its deep research
 * and who turned it on, and the ways to change them while it is not over.
 */
export function LimitsSection({ runId, view }: { runId: string; view: RunView }) {
  const t = useTranslations("run.limits");
  const format = useFormatter();
  const notify = useNotify();
  const currency = useCurrency();
  const may = useCan("deep_research");
  // What it spent moves while it works.
  const run = useRunLimits(runId, !isTerminal(view.phase));
  const change = useSetRunLimits();
  const [editing, setEditing] = useState(false);
  const r = run.data;
  if (!r) return null;
  const over = isTerminal(view.phase) || isTerminal(r.status as RunView["phase"]);
  const helper = r.parent_run_id != null;
  const money = (m: number) => (currency ? formatMoney(format, m, currency) : null);
  const spent = money(r.spent_micros);
  const budget = r.budget_micros != null ? money(r.budget_micros) : null;
  const research = r.research ?? null;
  const researchOn = research === "person" || research === "agent";
  const offReason = over ? t("over") : !researchOn && !may ? t("researchNotAllowed") : null;
  return (
    <section aria-label={t("title")} className="flex flex-col gap-2" data-testid="run-limits">
      <h3 className="m-0 text-xs font-semibold text-muted">{t("title")}</h3>
      <ul className="m-0 flex list-none flex-col gap-1 p-0 text-[13px]">
        <li className="flex items-start gap-2">
          <IconCoins size={15} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
          <span>
            {spent && budget
              ? t("spentOf", { spent, budget })
              : spent
                ? t("spent", { spent })
                : t("spentUnknown")}
          </span>
        </li>
        <li className="flex items-start gap-2">
          <IconPlayerPlay size={15} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
          <span>
            {r.time_limit_min != null
              ? t("workedOf", {
                  worked: formatMinutes(format, r.worked_min),
                  limit: formatMinutes(format, r.time_limit_min),
                })
              : t("worked", { worked: formatMinutes(format, r.worked_min) })}
          </span>
        </li>
        <li className="flex items-start gap-2">
          <IconTelescope size={15} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
          <span className="[overflow-wrap:anywhere]">
            {research === "agent"
              ? t("research.agent", { reason: r.research_reason ?? "" })
              : t(`research.${research ?? "none"}`)}
          </span>
        </li>
        {(r.thinking === "quick" || r.thinking === "deep") && (
          <li className="flex items-start gap-2">
            <IconBulb size={15} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
            <span className="[overflow-wrap:anywhere]">
              {t(`thinking.${r.thinking}`)}
              {r.thinking_unheard && ` ${t("thinkingUnheard", { model: r.thinking_unheard })}`}
            </span>
          </li>
        )}
        {r.rounds > r.went_on && (
          <li className="ms-6 text-xs text-muted">{t("rounds", { count: r.rounds - r.went_on })}</li>
        )}
        {r.went_on > 0 && <li className="ms-6 text-xs text-muted">{t("wentOn", { count: r.went_on })}</li>}
      </ul>
      {!helper && (
        <div className="flex flex-wrap gap-2">
          <DisabledReason reason={over ? t("over") : null}>
            <Button
              size="compact-sm"
              variant="light"
              leftSection={<IconCoins size={14} aria-hidden="true" />}
              disabled={over}
              onClick={() => setEditing(true)}
            >
              {t("change")}
            </Button>
          </DisabledReason>
          <DisabledReason reason={offReason}>
            <Button
              size="compact-sm"
              variant="light"
              leftSection={<IconTelescope size={14} aria-hidden="true" />}
              disabled={offReason !== null}
              loading={change.isPending && !editing}
              onClick={() =>
                change.mutate({ id: runId, change: { research: !researchOn } }, { onError: notify.error })
              }
            >
              {t(researchOn ? "researchOff" : "researchOn")}
            </Button>
          </DisabledReason>
        </div>
      )}
      <FormModal opened={editing} onClose={() => setEditing(false)} title={t("change")} size="md">
        <RequestLimitsForm
          initial={{ budgetMicros: r.budget_micros ?? null, minutes: r.time_limit_min ?? null }}
          busy={change.isPending}
          onCancel={() => setEditing(false)}
          onSubmit={(l) =>
            change.mutate(
              { id: runId, change: { budget_micros: l.budgetMicros, time_limit_min: l.minutes } },
              { onSuccess: () => setEditing(false), onError: notify.error },
            )
          }
        />
      </FormModal>
    </section>
  );
}
