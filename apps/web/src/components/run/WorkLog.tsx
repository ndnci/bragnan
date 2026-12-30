"use client";

import { UnstyledButton } from "@mantine/core";
import { formatMinutes } from "@bragnan/client/requestLimits";
import { subjectOf } from "@bragnan/client/tools";
import {
  plain,
  shownLines,
  workedSeconds,
  writtenIn,
  type ShownLine,
  type Work,
  type WorkLine,
} from "@bragnan/client/work";
import { IconChevronDown } from "@tabler/icons-react";
import { useFormatter, useLocale, useNow, useTranslations } from "next-intl";
import { useId, useState } from "react";
import { useFollowEnd } from "@/lib/followEnd";
import { isTerminal, type RunStep, type RunView } from "@/lib/runStream";
import { useToolTitle } from "@/lib/tools";
import { SUBJECT_ICONS } from "./stepIcons";
import "./workLog.css";

/**
 * What a request does on the way to its answer, as it does it (ADR-0236): what it thinks, what it says and its
 * actions. Folded under the time it worked once it is over, and opened with a click.
 */
export function WorkLog({
  view,
  folded = false,
}: {
  view: Pick<RunView, "phase" | "work" | "steps">;
  /** Its answer is being written, and there is not the room for both. */
  folded?: boolean;
}) {
  const t = useTranslations("run.work");
  const { work, steps, phase } = view;
  const done = isTerminal(phase);
  /** What the person last chose; without it, open while it works and leaves its answer the room. */
  const [chosen, setChosen] = useState<{ open: boolean; done: boolean } | null>(null);
  const open = chosen?.done === done ? chosen.open : !done && !folded;
  const id = useId();
  const lines = shownLines(work, steps);
  if (lines.length === 0) return null;
  return (
    <section
      className="work-log"
      data-testid="work-log"
      data-open={open || undefined}
      data-chosen={(open && chosen !== null) || undefined}
    >
      <UnstyledButton
        className="work-log-head"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setChosen({ open: !open, done })}
      >
        <span data-live={work.since !== null || undefined}>
          <Worked work={work} done={done} />
        </span>
        <IconChevronDown size={15} stroke={1.8} aria-hidden="true" />
      </UnstyledButton>
      <div id={id} hidden={!open} className="work-log-body">
        {open && <Lines lines={lines} live={!done} label={t("label")} />}
      </div>
    </section>
  );
}

function Worked({ work, done }: { work: Work; done: boolean }) {
  const t = useTranslations("run.work");
  const ta = useTranslations("activity");
  const format = useFormatter();
  const now = useNow({ updateInterval: work.since === null ? undefined : 1000 });
  const seconds = workedSeconds(work, now.getTime());
  const time = seconds < 90 ? ta("seconds", { seconds }) : formatMinutes(format, Math.round(seconds / 60));
  return t(done || work.since === null ? "worked" : "working", { time });
}

function Lines({ lines, live, label }: { lines: ShownLine<RunStep>[]; live: boolean; label: string }) {
  const { ref, ends } = useFollowEnd(live);
  return (
    <div
      ref={ref}
      className="work-log-box"
      role="group"
      aria-label={label}
      tabIndex={ends.above || ends.below ? 0 : undefined}
    >
      <ol className="work-log-lines">
        {lines.map((shown, i) => (
          <li key={shown.step?.id ?? i} data-kind={shown.step ? "step" : shown.line.kind}>
            {shown.step ? <Did step={shown.step} /> : <Aloud line={shown.line} />}
          </li>
        ))}
      </ol>
    </div>
  );
}

/** What it said or thought: words alone, since a page it read may have put a link or a picture in them. */
function Aloud({ line }: { line: Exclude<WorkLine, { kind: "step" }> }) {
  const t = useTranslations("run.work");
  const locale = useLocale();
  const [whole, setWhole] = useState(false);
  if (line.kind === "yours")
    return (
      <>
        <span className="sr-only">{t("yours")}: </span>
        <p dir="auto">{line.text}</p>
      </>
    );
  const text = plain(line.text);
  if (line.kind === "said") return <p dir="auto">{text}</p>;
  // Words that most people could not read: that it thinks is enough, and they are one press away.
  const written = writtenIn(text, locale);
  if (line.live ? written !== "theirs" : written === "other")
    return (
      <>
        <UnstyledButton className="work-log-apart" aria-expanded={whole} onClick={() => setWhole(!whole)}>
          {t(line.live ? "thinking" : "thoughtApart")}
          <IconChevronDown size={13} stroke={1.8} aria-hidden="true" />
        </UnstyledButton>
        {whole && <p dir="auto">{text}</p>}
      </>
    );
  const long = text.length > 220 || text.includes("\n");
  return (
    <>
      <span className="sr-only">{t("thought")}: </span>
      <p dir="auto" data-clamped={(long && !whole) || undefined} data-live={line.live || undefined}>
        {/* While it thinks, its last words are those to see. */}
        {line.live && !whole && text.length > 400 ? `…${text.slice(-400)}` : text}
      </p>
      {long && !line.live && (
        <UnstyledButton className="work-log-more" aria-expanded={whole} onClick={() => setWhole(!whole)}>
          {t(whole ? "less" : "more")}
        </UnstyledButton>
      )}
    </>
  );
}

function Did({ step }: { step: RunStep }) {
  const title = useToolTitle();
  const states = useTranslations("run.stage.state");
  const Icon = SUBJECT_ICONS[subjectOf(step)];
  const state = step.status === "failed" ? "failed" : step.status === "succeeded" ? "done" : "now";
  return (
    <>
      <Icon size={15} stroke={1.7} aria-hidden="true" />
      <span data-state={state}>
        <span dir="auto">{title(step.tool, step.title)}</span>
        {step.summary && (
          <span className="text-muted" dir="auto">
            {" · "}
            {step.summary}
          </span>
        )}
        <span className="sr-only">, {states(state)}</span>
      </span>
    </>
  );
}
