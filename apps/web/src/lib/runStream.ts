"use client";

import { givesWay, handedBy, type GivesWay, type OtherRequest } from "@bragnan/client/urgent";
import { blockedOf, type Blocked } from "@bragnan/client/blocks";
import { readCheck, type Check } from "@bragnan/client/check";
import { trapOf, type Trap } from "@bragnan/client/run";
import { type Shown, readService, type AskedService } from "@bragnan/client/asked";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { picturesUnseen, type PicturesUnseen } from "@bragnan/client/modelTrouble";
import { readAsks, type ServerAsks } from "@bragnan/client/question";
import type { PlanStep } from "@bragnan/client/stages";
import {
  NO_WORK,
  withAloud,
  withPhase,
  withStep,
  withThought,
  withYours,
  type Work,
} from "@bragnan/client/work";
import { findPlace, type GuideStep } from "./guide";
import { LiveSource } from "./liveSource";
import { CatchUp } from "./catchUp";
import { isCut } from "./offline/device";
import { keepRequest, keptRequest } from "./offline/requests";
import { keepOver, overAs } from "./runsOver";
import { requestQuery } from "./api";
import { inboxKeys } from "./queryKeys";
import { useUi, type PresenceState } from "./store";
import { signalUniverse as signal } from "@bragnan/presence/universe";

export type { PlanStep } from "@bragnan/client/stages";

export type RunPhase =
  "queued" | "running" | "waiting_user" | "paused" | "succeeded" | "failed" | "cancelled";

export interface RunStep {
  id: string;
  kind: string;
  title: string;
  tool: string | null;
  status: string;
  summary: string | null;
  /** What the step created or changed (a task, an automation…), to open from the result. */
  subject: { kind: string; id: string } | null;
  /** What it waits for while it runs, or what was full when it failed (ADR-0142). */
  blocked?: Blocked | null;
  /** Since when it waits. */
  since?: string | null;
  /** What it brought back was made to steer Bragnan (ADR-0196). */
  trap?: Trap | null;
}

export interface PendingApproval {
  id: string;
  tool: string;
  title: string;
  risk: "low" | "sensitive" | "critical";
  summary: string;
  canRemember: boolean;
  /** The connected service it goes to: everything of it can be allowed for longer. */
  service: AskedService | null;
  /** The name of the automation that asks, and will again at each run (ADR-0268). */
  automation: string | null;
  /** What a connected service asks, instead of an approval (ADR-0164). */
  question: ServerAsks | null;
  /** `outside_content` or `unknown_address` when asked because of what the request read (ADR-0039). */
  reason: string | null;
  /** What it would send, what does not fit, or what a check says (`secret`, `second_opinion`, `own_check`). */
  reasonDetail: string | null;
  /** The site it wants to open, for `unknown_address`. */
  site: string | null;
  /** Those asked at the same time share it. */
  batchId: string;
  /** It keeps asking for addresses, and nothing lets it search the web here. */
  searchMissing: boolean;
  shown: Shown[];
  /** Unix seconds. */
  expiresAt: number;
  /** `pending` until answered, then the resolution. */
  status: string;
}

export interface ModelFallback {
  fromModel: string;
  toModel: string;
  toProvider: string;
}

/** A model that did not answer, and what is done about it, until something comes of it (ADR-0085). */
export type ModelTrouble =
  | {
      kind: "retry";
      model: string;
      /** The new attempt, from 1, and how many there can be. */
      attempt: number;
      attempts: number;
      /** How long before it is made, in milliseconds. */
      wait: number;
    }
  | ({ kind: "fallback" } & ModelFallback);

/** Why a request stopped before its end, as the server names it. */
export const STOP_REASONS = [
  "max_steps",
  "max_tool_calls",
  "budget_exceeded",
  "loop_detected",
  "no_progress",
  "time_limit",
  "request_budget",
  "cost_unknown",
] as const;

/** The limits a request the person waits for pauses at, with what it found (ADR-0098). */
export const LIMIT_REASONS = [
  "max_steps",
  "max_tool_calls",
  "budget_exceeded",
  "time_limit",
  "request_budget",
  "cost_unknown",
] as const;

/** A request that stopped before its end, and the answers to choose from to go on (or none). */
export interface RunStopped {
  reason: (typeof STOP_REASONS)[number] | null;
  choices: string[];
  /** It waits at a limit with what it found, for more or for its conclusion (ADR-0098). */
  limit: boolean;
}

/** What a request was given beyond the instance's limits, and who turned deep research on. */
export interface RunLimits {
  /** Its own budget, in micro-units of the instance's currency. */
  budgetMicros: number | null;
  /** The minutes it may work. */
  minutes: number | null;
  /** `person`, `agent` (with `reason`) or `never` (turned off by the person). */
  research: "person" | "agent" | "never" | null;
  reason: string | null;
  /** How many times the instance's limits were given again. */
  rounds: number;
  /** How many of them it went on by itself, and how often it may (ADR-0223). */
  wentOn: number;
  wentOnMost: number;
}

/** What a request in deep research said of its progress (`share_progress`). */
export interface RunReport {
  text: string;
  at: string;
}

export interface BudgetNotice {
  /** `alert` (threshold reached) or `exceeded`. */
  level: string;
  scope: string;
  period: string;
}

export interface RoutedContext {
  id: string;
  title: string;
  /** The context was created for this message. */
  created: boolean;
  /** How it was chosen (`explicit`, `pinned`, `mention`, `continuation`, `similar`, `recent`, `new`...). */
  decision: string;
  /** The topic it was moved out of. */
  from: { id: string; title: string } | null;
  /** Where it could go, when filing by itself is not wanted; `id` is null for a new topic. */
  proposed: { id: string | null; title: string } | null;
  /** It joined this topic by itself: the title of one of its own, if that was wrong. */
  apart: string | null;
  /** The person asked for a new topic. */
  askedNew: boolean;
  /** The person had filed a close request there by hand. */
  learned: boolean;
}

export interface UsedMemory {
  kind: "memory" | "chunk";
  id: string;
  snippet: string;
  status: string;
  sourceTitle: string | null;
}

/**
 * Which model took the request: a tier of the profile (light, main), the performance models it
 * moved to for code, or the model the person chose (ADR-0076).
 */
export interface ModelRouting {
  tier: "light" | "main" | "performance";
  /**
   * `simple`, `action`, `long_request`…, `escalated` when the light model handed over, `chosen`
   * for a model the person chose, `writes_code`, `code_helper` or `stuck` (it went round in
   * circles) for the performance models.
   */
  reason: string;
  model: string;
  /** The action that made the run hand over. */
  tool: string | null;
  /** Who chose the model: `message` (this message only) or `kept` (every message). */
  chosenBy: string | null;
}

/**
 * Images, videos or sounds a model created in this request, kept in Files (ADR-0086); Office files the
 * assistant wrote (ADR-0162), which name no model.
 */
export interface CreatedMedia {
  model: string;
  service: string;
  files: { id: string; name: string; mime: string }[];
}

/** Reads what the server says was created; a reconnection says it again. */
export function withCreated(shown: CreatedMedia[], payload: Record<string, unknown>): CreatedMedia[] {
  const known = new Set(shown.flatMap((m) => m.files.map((f) => f.id)));
  const files = (Array.isArray(payload.files) ? (payload.files as Record<string, unknown>[]) : []).flatMap(
    (f) =>
      typeof f.id === "string" && !known.has(f.id)
        ? [{ id: f.id, name: String(f.name ?? ""), mime: String(f.mime ?? "") }]
        : [],
  );
  if (files.length === 0) return shown;
  return [...shown, { model: String(payload.model ?? ""), service: String(payload.service ?? ""), files }];
}

export interface RunView {
  phase: RunPhase;
  /** What happened before this page came is being read: it is shown whole, in a moment. */
  reading: boolean;
  pauseRequested: boolean;
  /** The request it waits for (ADR-0172, ADR-0173): it goes on by itself after it. */
  givesWay: GivesWay | null;
  /** The request that handed it over. */
  handedBy: OtherRequest | null;
  cancelRequested: boolean;
  /** Tool calls and helper work, in order (model steps are not listed). */
  steps: RunStep[];
  plan: PlanStep[];
  approvals: PendingApproval[];
  /** Streamed text, replaced by the persisted message when it arrives. */
  text: string;
  /** The text goes on: it is being written on this screen, not read again. */
  writing: boolean;
  error: { code: string; message: string } | null;
  model: string | null;
  tokens: number;
  /** Sum of known costs, in micro-units of `currency`; `costUnknown` when a call had no price. */
  costMicros: number;
  costUnknown: boolean;
  currency: string | null;
  estimated: boolean;
  fallbacks: ModelFallback[];
  trouble: ModelTrouble | null;
  /** Set when it stopped before its end. */
  stopped: RunStopped | null;
  /** Null until the request was given something of its own (`run.limits`). */
  limits: RunLimits | null;
  reports: RunReport[];
  /** The person asked for what it found so far: it writes its conclusion. */
  concluding: boolean;
  budgets: BudgetNotice[];
  context: RoutedContext | null;
  memory: UsedMemory[];
  created: CreatedMedia[];
  routing: ModelRouting | null;
  /** The pictures its model could not read: it answered without them (ADR-0145). */
  unseen: PicturesUnseen | null;
  /** Places the agent wants to show (the last guide it prepared). */
  guide: { id: string; steps: GuideStep[] } | null;
  /** What it thought, said and did on the way, and how long it worked (ADR-0236). */
  work: Work;
  /** When it was last put in the queue, at first or to be taken up again. */
  queuedAt: string | null;
  /** The check of its answer before it is given (ADR-0237). */
  check: Check | null;
}

const terminal = new Set<RunPhase>(["succeeded", "failed", "cancelled"]);

export const NOTHING_YET: RunView = {
  phase: "queued",
  reading: true,
  pauseRequested: false,
  givesWay: null,
  handedBy: null,
  cancelRequested: false,
  steps: [],
  plan: [],
  approvals: [],
  text: "",
  writing: false,
  error: null,
  model: null,
  tokens: 0,
  costMicros: 0,
  costUnknown: false,
  currency: null,
  estimated: false,
  fallbacks: [],
  trouble: null,
  stopped: null,
  limits: null,
  reports: [],
  concluding: false,
  budgets: [],
  context: null,
  memory: [],
  created: [],
  routing: null,
  unseen: null,
  guide: null,
  work: NO_WORK,
  queuedAt: null,
  check: null,
};

/** It waits, for an answer or to be taken up: it writes nothing. */
export const isWaiting = (v: Pick<RunView, "phase" | "approvals">): boolean =>
  v.phase === "waiting_user" || v.phase === "paused" || v.approvals.some((a) => a.status === "pending");

/**
 * With a piece of its answer, or all of it so far (`whole`). What it had written before it waited is sent after that to
 * a page that comes, or comes back after a cut: it does not say that it writes again.
 */
export function withWritten(v: RunView, text: string, whole: boolean): RunView {
  const said = { ...v, text: whole ? text : v.text + text };
  return isWaiting(v) ? said : { ...said, phase: "running", trouble: null, writing: true };
}

/**
 * Follows a run over Server-Sent Events. The browser resumes automatically with `Last-Event-ID`
 * after network hiccups, and a page opened in the middle of a request gets all of it: persisted events
 * are replayed by the server, with the answer as far as it is written, until the final
 * `message.created` event takes its place. Mount it keyed by run id.
 *
 * What happened before is not lived again: it is shown whole, and neither the sphere nor the universe acts it out.
 * Once over, a request is not read again when it comes back on screen (runsOver.ts).
 *
 * `fresh`: it was just sent from here, there is nothing before. `quiet`: another request is the one on screen, the
 * sphere says nothing of this one.
 */
export function useRunStream(runId: string, { fresh = false, quiet = false } = {}): RunView {
  const [first] = useState<RunView>(() => overAs(runId) ?? { ...NOTHING_YET, reading: !fresh });
  const [view, setShown] = useState(first);
  const tellPresence = useUi((s) => s.setPresence);
  const qc = useQueryClient();

  useEffect(() => {
    if (!terminal.has(view.phase)) return;
    keepOver(runId, view);
    keepRequest(runId, view);
  }, [runId, view]);

  useEffect(() => {
    if (overAs(runId)) return;
    let now = first;
    let wanted: PresenceState = "thinking";
    let left = false;
    /** Nobody answers: what this device kept of it, if it did. */
    const fromHere = () =>
      void keptRequest(runId).then((kept) => {
        if (!kept || left || now.phase !== "queued") return;
        source.close();
        past.stop();
        keepOver(runId, kept);
        setShown(kept);
        if (!quiet) tellPresence("idle");
      });
    const past = new CatchUp(() => {
      if (isCut()) fromHere();
      setView((v) => ({ ...v, reading: false }));
      if (!terminal.has(now.phase)) setPresence(wanted);
    }, !first.reading);
    const setView = (change: (v: RunView) => RunView) => {
      now = change(now);
      if (past.done) setShown(now);
      else past.heard();
    };
    const setPresence = (presence: PresenceState) => {
      wanted = presence;
      if (!quiet && past.done) tellPresence(presence);
    };
    const signalUniverse: typeof signal = (event) => {
      if (!quiet && past.done) signal(event);
    };
    const source = new LiveSource(`/api/v1/runs/${runId}/events/stream`, true);
    let streamed = false;
    let settle: ReturnType<typeof setTimeout> | undefined;
    setPresence("thinking");
    if (isCut()) fromHere();

    const parse = (e: MessageEvent<string>): Record<string, unknown> => {
      try {
        return JSON.parse(e.data) as Record<string, unknown>;
      } catch {
        return {};
      }
    };

    source.addEventListener("past", (e) => {
      if (parse(e as MessageEvent<string>).read === true) past.end();
      else past.expect();
    });
    source.addEventListener("message.delta", (e) => {
      // A piece to add, or all of it so far for a page that came in the middle of it.
      const { text = "", whole = false } = parse(e as MessageEvent<string>) as {
        text?: string;
        whole?: boolean;
      };
      if (!text) return;
      // Written now: all that came before was read.
      const waits = isWaiting(now);
      setView((v) => withWritten(v, text, whole));
      if (waits) return;
      past.end();
      if (!streamed) {
        streamed = true;
        setPresence("speaking");
      }
    });
    source.addEventListener("thought.delta", (e) => {
      const { text = "" } = parse(e as MessageEvent<string>) as { text?: string };
      if (!text || isWaiting(now)) return;
      setView((v) => ({ ...v, phase: "running", trouble: null, work: withThought(v.work, text) }));
      past.end();
    });
    source.addEventListener("run.aloud", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as Record<string, unknown>;
      const said = p.kind === "said";
      // What was said before some actions is no part of the answer.
      setView((v) => ({
        ...v,
        ...(said ? { text: "", writing: false } : {}),
        work: withAloud(v.work, p),
      }));
      if (said) streamed = false;
    });
    source.addEventListener("run.check", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as Record<string, unknown>;
      setView((v) => ({ ...v, check: readCheck(p) ?? v.check }));
    });
    source.addEventListener("message.created", (e) => {
      const payload = (parse(e as MessageEvent<string>).payload ?? {}) as { content?: string; role?: string };
      // What the person wrote while it worked does not replace the answer.
      if (payload.role === "user") {
        setView((v) => ({ ...v, work: withYours(v.work, payload.content ?? "") }));
        return;
      }
      if (payload.content)
        setView((v) => ({ ...v, trouble: null, writing: false, text: payload.content ?? v.text }));
    });
    source.addEventListener("step.created", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        step_id?: string;
        kind?: string;
        title?: string;
        tool?: string | null;
        status?: string;
      };
      // What it said before an action is over once it acts.
      if (p.kind === "tool") streamed = false;
      setPresence(streamed ? "speaking" : p.kind === "tool" ? "working" : "thinking");
      if (!p.step_id || p.kind === "model") return;
      const step: RunStep = {
        id: p.step_id,
        kind: p.kind ?? "tool",
        title: p.title ?? p.tool ?? "",
        tool: p.tool ?? null,
        status: p.status ?? "running",
        summary: null,
        subject: null,
      };
      setView((v) =>
        v.steps.some((s) => s.id === step.id)
          ? v
          : { ...v, trouble: null, steps: [...v.steps, step], work: withStep(v.work, step.id) },
      );
    });
    source.addEventListener("step.updated", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        step_id?: string;
        status?: string;
        summary?: string | null;
        subject?: { kind?: string; id?: string } | null;
        blocked?: unknown;
        since?: string | null;
        trap?: unknown;
      };
      if (!p.step_id) return;
      const subject = p.subject?.kind && p.subject.id ? { kind: p.subject.kind, id: p.subject.id } : null;
      // A setting changed from the chat (ADR-0040): reload what the app shows.
      if (!quiet && past.done && subject?.kind === "settings" && p.status === "succeeded")
        void qc.invalidateQueries();
      setView((v) => ({
        ...v,
        steps: v.steps.map((s) =>
          s.id === p.step_id
            ? {
                ...s,
                status: p.status ?? s.status,
                summary: p.summary ?? s.summary,
                subject: subject ?? s.subject,
                blocked: blockedOf(p.blocked),
                since: p.since ?? null,
                trap: trapOf(p.trap),
              }
            : s,
        ),
      }));
    });
    source.addEventListener("plan.updated", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as { steps?: PlanStep[] };
      if (Array.isArray(p.steps)) setView((v) => ({ ...v, plan: p.steps ?? [] }));
    });
    source.addEventListener("approval.requested", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        approval_id?: string;
        tool?: string;
        title?: string;
        risk?: PendingApproval["risk"];
        summary?: string;
        can_remember?: boolean;
        service?: unknown;
        automation?: string | null;
        question?: unknown;
        reason?: string | null;
        reason_detail?: string | null;
        site?: string | null;
        batch_id?: string;
        search_missing?: boolean;
        shown?: Shown[];
        expires_at?: number;
      };
      if (!p.approval_id) return;
      const a: PendingApproval = {
        id: p.approval_id,
        tool: p.tool ?? "",
        title: p.title ?? p.tool ?? "",
        risk: p.risk ?? "sensitive",
        summary: p.summary ?? "",
        shown: p.shown ?? [],
        canRemember: p.can_remember ?? false,
        service: readService(p.service),
        automation: p.automation ?? null,
        question: readAsks(p.question),
        reason: p.reason ?? null,
        reasonDetail: p.reason_detail ?? null,
        site: p.site ?? null,
        batchId: p.batch_id ?? p.approval_id,
        searchMissing: p.search_missing ?? false,
        expiresAt: p.expires_at ?? 0,
        status: "pending",
      };
      setPresence("waitingConfirmation");
      // The sphere's badge and the inbox count pending approvals.
      if (!quiet) void qc.invalidateQueries({ queryKey: inboxKeys.count });
      setView((v) => (v.approvals.some((x) => x.id === a.id) ? v : { ...v, approvals: [...v.approvals, a] }));
    });
    source.addEventListener("approval.resolved", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as { approval_id?: string; status?: string };
      if (!quiet) void qc.invalidateQueries({ queryKey: inboxKeys.count });
      setView((v) => ({
        ...v,
        approvals: v.approvals.map((a) =>
          a.id === p.approval_id ? { ...a, status: p.status ?? a.status } : a,
        ),
      }));
    });
    source.addEventListener("usage", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        model?: string;
        tokens_in?: number;
        tokens_out?: number;
        cost_micros?: number | null;
        currency?: string;
        estimated?: boolean;
      };
      setView((v) => ({
        ...v,
        model: p.model ?? v.model,
        tokens: v.tokens + (p.tokens_in ?? 0) + (p.tokens_out ?? 0),
        costMicros: v.costMicros + (p.cost_micros ?? 0),
        costUnknown: v.costUnknown || p.cost_micros == null,
        currency: p.currency ?? v.currency,
        estimated: v.estimated || !!p.estimated,
      }));
    });
    source.addEventListener("model.routed", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        tier?: string;
        reason?: string;
        model?: string;
        tool?: string | null;
        chosen_by?: string | null;
      };
      const handedOver = ["escalated", "writes_code", "stuck"].includes(p.reason ?? "");
      setView((v) => ({
        ...v,
        // The partial text of the model that handed over is superseded by the next one's answer.
        text: handedOver ? "" : v.text,
        routing: {
          tier: p.tier === "light" ? "light" : p.tier === "performance" ? "performance" : "main",
          reason: p.reason ?? "",
          model: p.model ?? "",
          tool: p.tool ?? null,
          chosenBy: p.chosen_by ?? null,
        },
      }));
    });
    source.addEventListener("pictures.unseen", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as Record<string, unknown>;
      setView((v) => ({ ...v, unseen: picturesUnseen(p) }));
    });
    source.addEventListener("model.fallback", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        from_model?: string;
        to_model?: string;
        to_provider?: string;
      };
      const fallback = {
        fromModel: p.from_model ?? "",
        toModel: p.to_model ?? "",
        toProvider: p.to_provider ?? "",
      };
      setView((v) => ({
        ...v,
        fallbacks: [...v.fallbacks, fallback],
        trouble: { kind: "fallback", ...fallback },
      }));
    });
    source.addEventListener("model.retry", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        model?: string;
        attempt?: number;
        attempts?: number;
        wait_ms?: number;
      };
      const trouble: ModelTrouble = {
        kind: "retry",
        model: p.model ?? "",
        attempt: p.attempt ?? 1,
        attempts: p.attempts ?? 1,
        wait: p.wait_ms ?? 0,
      };
      setView((v) => ({ ...v, trouble }));
    });
    source.addEventListener("run.choices", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        reason?: string;
        choices?: unknown;
        limit?: boolean;
      };
      const choices = Array.isArray(p.choices) ? p.choices.filter((c) => typeof c === "string") : [];
      const reason = STOP_REASONS.find((r) => r === p.reason) ?? null;
      setView((v) => ({ ...v, stopped: { reason, choices, limit: p.limit === true } }));
    });
    source.addEventListener("run.limits", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        budget_micros?: number | null;
        time_limit_min?: number | null;
        research?: string | null;
        research_reason?: string | null;
        rounds?: number;
        went_on?: number;
        went_on_most?: number;
      };
      const research = (["person", "agent", "never"] as const).find((r) => r === p.research) ?? null;
      // Its marks above the question, and the switch of the message box.
      void qc.invalidateQueries({ queryKey: requestQuery(runId).queryKey });
      setView((v) => ({
        ...v,
        limits: {
          budgetMicros: p.budget_micros ?? null,
          minutes: p.time_limit_min ?? null,
          research,
          reason: p.research_reason ?? null,
          rounds: p.rounds ?? 0,
          wentOn: p.went_on ?? 0,
          wentOnMost: p.went_on_most ?? v.limits?.wentOnMost ?? 0,
        },
      }));
      void qc.invalidateQueries({ queryKey: ["runs", "limits", runId] });
    });
    source.addEventListener("run.report", (e) => {
      const event = parse(e as MessageEvent<string>);
      const text = ((event.payload ?? {}) as { text?: string }).text;
      if (!text) return;
      const at = typeof event.created_at === "string" ? event.created_at : new Date().toISOString();
      setView((v) => ({ ...v, reports: [...v.reports, { text, at }] }));
    });
    source.addEventListener("budget.alert", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        level?: string;
        budget?: { scope?: string; period?: string };
      };
      setView((v) => ({
        ...v,
        budgets: [
          ...v.budgets,
          {
            level: p.level ?? "alert",
            scope: p.budget?.scope ?? "user",
            period: p.budget?.period ?? "total",
          },
        ],
      }));
    });
    source.addEventListener("context.routed", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        context_id?: string;
        title?: string;
        created?: boolean;
        decision?: string;
        from?: { id: string; title: string } | null;
        proposed?: { context_id: string | null; title: string } | null;
        apart?: string | null;
        asked_new?: boolean;
        learned?: boolean;
      };
      // Known topic: its planet lights up. New one: it leaves the sphere once the graph has it.
      if (p.created) signalUniverse({ type: "learnt" });
      else if (p.context_id) signalUniverse({ type: "recalled", ids: [p.context_id] });
      setView((v) => ({
        ...v,
        context: {
          id: p.context_id ?? "",
          title: p.title ?? "",
          created: !!p.created,
          decision: p.decision ?? "",
          from: p.from ?? null,
          proposed: p.proposed ? { id: p.proposed.context_id, title: p.proposed.title } : null,
          apart: p.apart ?? null,
          askedNew: !!p.asked_new,
          learned: !!p.learned,
        },
      }));
    });
    source.addEventListener("memory.used", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        items?: {
          kind?: string;
          id?: string;
          snippet?: string;
          status?: string;
          source_title?: string | null;
        }[];
        nodes?: string[];
      };
      if (p.nodes?.length) signalUniverse({ type: "recalled", ids: p.nodes });
      setView((v) => ({
        ...v,
        memory: (p.items ?? []).map((i) => ({
          kind: i.kind === "chunk" ? "chunk" : "memory",
          id: i.id ?? "",
          snippet: i.snippet ?? "",
          status: i.status ?? "",
          sourceTitle: i.source_title ?? null,
        })),
      }));
    });
    source.addEventListener("media.created", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as Record<string, unknown>;
      setView((v) => ({ ...v, created: withCreated(v.created, p) }));
    });
    source.addEventListener("guide.shown", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        step_id?: string;
        steps?: { place?: string; text?: string }[];
      };
      const steps = (p.steps ?? []).flatMap((s) =>
        s.place && s.text && findPlace(s.place) ? [{ place: s.place, text: s.text }] : [],
      );
      if (steps.length > 0) setView((v) => ({ ...v, guide: { id: p.step_id ?? "", steps } }));
    });
    source.addEventListener("run.status", (e) => {
      const event = parse(e as MessageEvent<string>);
      const p = (event.payload ?? {}) as {
        status?: RunPhase;
        error?: { code: string; message: string };
        pause_requested?: boolean;
        gives_way_to?: unknown;
        waits_for?: unknown;
        handed_by?: unknown;
        cancel_requested?: boolean;
        conclude?: boolean;
        accept_all?: boolean;
        stopped_at?: string;
      };
      // Changed here or elsewhere: the message box shows it (`accepting.ts`).
      if (p.accept_all !== undefined) void qc.invalidateQueries({ queryKey: requestQuery(runId).queryKey });
      const phase = p.status;
      if (!phase) return;
      if (phase !== "running") streamed = false;
      setView((v) => ({
        ...v,
        phase,
        work: withPhase(v.work, phase, event.created_at, p.stopped_at),
        queuedAt: phase === "queued" && typeof event.created_at === "string" ? event.created_at : v.queuedAt,
        writing: phase === "running" && v.writing,
        // Going on again: what stopped it is over.
        stopped: phase === "queued" || phase === "running" ? null : v.stopped,
        concluding: p.conclude ?? (phase === "queued" || phase === "running" ? v.concluding : false),
        trouble: phase === "running" ? v.trouble : null,
        // Taken up again: why it had failed is over too.
        error: phase === "queued" || phase === "running" ? null : (p.error ?? v.error),
        pauseRequested: phase === "running" ? (p.pause_requested ?? v.pauseRequested) : false,
        givesWay: givesWay(p),
        handedBy: handedBy(p) ?? v.handedBy,
        // It stopped: taken up again, nothing asks it to stop any more.
        cancelRequested: !terminal.has(phase) && (p.cancel_requested ?? v.cancelRequested),
      }));
      if (phase === "paused") setPresence(now.stopped?.limit ? "waitingConfirmation" : "idle");
      if (phase === "waiting_user") setPresence("waitingConfirmation");
      if (terminal.has(phase)) {
        source.close();
        if (!past.done) {
          past.end();
          return;
        }
        // What was remembered, filed or indexed meanwhile joins the universe.
        signalUniverse({ type: "learnt" });
        if (phase === "succeeded") {
          setPresence("success");
          settle = setTimeout(() => setPresence("idle"), 1600);
        } else if (phase === "failed") {
          setPresence("error");
        } else {
          setPresence("idle");
        }
      }
    });

    return () => {
      left = true;
      past.stop();
      source.close();
      if (settle) clearTimeout(settle);
      // No longer on screen: the sphere does not go on with a request that does.
      if (useUi.getState().presence !== "offline") setPresence("idle");
    };
  }, [runId, tellPresence, qc, first, quiet]);

  return view;
}

export function isTerminal(phase: RunPhase) {
  return terminal.has(phase);
}
