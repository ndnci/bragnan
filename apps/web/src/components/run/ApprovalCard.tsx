"use client";

import { Anchor, Button, Menu, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconBrowser,
  IconCheck,
  IconChecks,
  IconClock,
  IconClockPlay,
  IconInfinity,
  IconMessageCheck,
  IconRepeat,
  IconSearch,
  IconShieldQuestion,
} from "@tabler/icons-react";
import {
  acceptable,
  longerAbout,
  whatIsAsked,
  whyAsked,
  type Shown,
  type AskedService,
} from "@bragnan/client/asked";
import type { ServerAsks } from "@bragnan/client/question";
import { useTranslations } from "next-intl";
import { useId, useState, type ReactNode } from "react";
import { useAccepting } from "@/lib/accepting";
import { useCan } from "@/lib/access";
import { useDecideApproval, type Remember } from "@/lib/api";
import { useFades } from "@/lib/fades";
import { useUi } from "@/lib/store";
import { useToolTitle } from "@/lib/tools";
import { CodeBlock } from "../answer/CodeBlock";
import { AnswerMenu } from "../AnswerMenu";
import { Explained, InfoBadge } from "../Explain";
import { useNotify } from "../panels/ui";
import { PhoneQuestion } from "./PhoneQuestion";
import { ServerQuestion } from "./ServerQuestion";

/** What the card needs of a request for approval, wherever it comes from. */
export interface Asked {
  id: string;
  tool: string;
  title: string;
  risk: string;
  summary: string;
  /** What to show, one thing after the other; empty when `summary` says everything. */
  shown: Shown[];
  canRemember: boolean;
  /** The connected service it goes to: everything of it can be allowed for longer. */
  service: AskedService | null;
  /** The name of the automation that asks, and will again at each run (ADR-0268). */
  automation: string | null;
  /** What a connected service asks, instead of an approval. */
  question: ServerAsks | null;
  reason: string | null;
  /** What it would send, what does not fit, or what a check says (`secret`, `second_opinion`, `own_check`). */
  reasonDetail: string | null;
  searchMissing: boolean;
}

/** What waits for the person: an action to allow, a question of a connected service, or one for their phone. */
export function ApprovalCard(props: Parameters<typeof ActionCard>[0]) {
  const [first] = props.asked;
  if (first.question?.phone)
    return (
      <PhoneQuestion key={first.id} id={first.id} asks={first.question.phone}>
        {props.children}
      </PhoneQuestion>
    );
  if (first.question)
    return (
      <ServerQuestion key={first.id} id={first.id} asks={first.question}>
        {props.children}
      </ServerQuestion>
    );
  return <ActionCard {...props} />;
}

/**
 * Actions that wait for the person: what they are, how risky, and the answer. Those asked at the same
 * time are answered at once, or one by one. "Allow" is about them; its arrow allows everything of
 * the same kind for longer (ADR-0117).
 */
function ActionCard({
  asked,
  onLive,
  runId,
  waits = false,
  children,
}: {
  /** Asked at the same time, the oldest first: never empty. */
  asked: readonly [Asked, ...Asked[]];
  onLive?: () => void;
  /** The request on screen: everything can be accepted in its conversation from here (ADR-0283). */
  runId?: string;
  /** That request stands still until this is answered. */
  waits?: boolean;
  children?: ReactNode;
}) {
  const t = useTranslations("run.approval");
  const ta = useTranslations("acceptAll");
  const notify = useNotify();
  const decide = useDecideApproval();
  const title = useToolTitle();
  const label = useId();
  const fades = useFades<HTMLDivElement>();
  const [oneByOne, setOneByOne] = useState(false);
  const [first] = asked;
  const shown = oneByOne ? [first] : asked;
  const several = shown.length > 1;
  // The assistant handed the browser over: the answer is "done" or "stop".
  const handover = onLive !== undefined;
  const action = title(first.tool, first.title);
  const why = whyAsked(first.reason, first.reasonDetail);
  const answer = (approve: boolean, remember: Remember = "once", covers: Covers = "action") =>
    decide.mutate(
      {
        id: first.id,
        approve,
        remember,
        all: several,
        service: covers === "service",
        everything: covers === "everything",
      },
      { onError: notify.error },
    );
  /** A critical action of a connected service can be allowed for longer (ADR-0225); one of Bragnan cannot. */
  const everyTime = first.risk === "critical" && !first.canRemember;
  const about = longerAbout(first.reason);
  const accepting = useAccepting(runId ? { id: runId } : null);
  // Not under a card that would wait all the same, nor in a conversation where it is on already.
  const onAcceptAll =
    accepting &&
    !accepting.on &&
    !accepting.shared &&
    !handover &&
    !first.automation &&
    acceptable(first.reason)
      ? () => accepting.set(true)
      : undefined;
  return (
    <div
      role="group"
      aria-labelledby={label}
      className="flex flex-col gap-2.5 text-start"
      data-testid="approval-card"
    >
      <div className="flex items-center gap-2">
        <IconShieldQuestion size={18} className="shrink-0 text-warn" aria-hidden="true" />
        <p id={label} className="m-0 flex-1 text-sm font-medium">
          {handover
            ? t("handover.title")
            : several
              ? t("titleSeveral", { action, count: shown.length })
              : t("title", { action })}
        </p>
        <InfoBadge
          info={t(
            `riskInfo.${first.risk !== "critical" || everyTime ? first.risk : about === "noDoubt" ? "free" : "service"}`,
          )}
          size="xs"
          variant="light"
          color={first.risk === "critical" ? "red" : "yellow"}
        >
          {t(`risk.${first.risk}`)}
        </InfoBadge>
      </div>
      <div
        // Scrolls when it is long: with the keyboard too.
        tabIndex={0}
        role="group"
        aria-label={t("what")}
        ref={fades}
        className={`fades overflow-y-auto text-xs text-muted ${
          shown.some((a) => a.shown.some((s) => s.code)) ? "max-h-[260px]" : "max-h-[132px]"
        }`}
      >
        {several ? (
          <ul className="m-0 flex list-none flex-col gap-1 p-0">
            {shown.map((a) => (
              <li key={a.id} className="border-s-2 border-line ps-2">
                <What asked={a} />
              </li>
            ))}
          </ul>
        ) : (
          <What asked={first} />
        )}
      </div>
      {why &&
        (why.care ? (
          <Alert color="orange" variant="light" p="xs" data-testid="approval-why">
            {t(why.text, { why: first.reasonDetail ?? "" })}
          </Alert>
        ) : (
          <p className="m-0 text-[11px] text-muted" data-testid="approval-outside-content">
            {t(why.text)}
          </p>
        ))}
      {asked.some((a) => a.searchMissing) && <SearchMissing />}
      {first.automation && first.canRemember && (
        <div
          className="flex flex-col items-start gap-1.5 rounded-xl bg-accent/10 px-2.5 py-2"
          data-testid="approval-automation"
        >
          <p className="m-0 text-[11px] [overflow-wrap:anywhere]">{t("from", { name: first.automation })}</p>
          <div className="flex flex-wrap gap-1.5">
            <Explained info={t("everyRunAbout", { action })}>
              <Button
                size="compact-xs"
                radius="xl"
                variant="light"
                leftSection={<IconRepeat size={14} aria-hidden="true" />}
                disabled={decide.isPending}
                onClick={() => answer(true, "automation")}
              >
                {t("everyRun")}
              </Button>
            </Explained>
            <Explained info={t("everyAutomationAbout", { action })}>
              <Button
                size="compact-xs"
                radius="xl"
                variant="light"
                leftSection={<IconClockPlay size={14} aria-hidden="true" />}
                disabled={decide.isPending}
                onClick={() => answer(true, "automations")}
              >
                {t("everyAutomation")}
              </Button>
            </Explained>
          </div>
        </div>
      )}
      {handover && (
        <div className="flex flex-wrap items-center gap-2">
          <Button size="compact-sm" leftSection={<IconBrowser size={16} />} onClick={onLive}>
            {t("handover.open")}
          </Button>
          <p className="m-0 text-[11px] text-muted">{t("handover.hint")}</p>
        </div>
      )}
      {accepting?.on && waits && !handover && (
        <p className="m-0 text-[11px] text-muted" data-testid="approval-still">
          {ta("still")}
        </p>
      )}
      {/* Not beside a yes that holds for the whole request, which says how long, nor where everything can be accepted. */}
      {everyTime && !accepting?.on && !onAcceptAll && !first.shown.some((s) => s.name === "for_minutes") && (
        <p className="m-0 text-[11px] text-muted">{t("everyTime")}</p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        {asked.length > 1 && (
          <Anchor component="button" type="button" size="11px" onClick={() => setOneByOne((v) => !v)}>
            {oneByOne ? t("together", { count: asked.length }) : t("oneByOne")}
          </Anchor>
        )}
        {children}
        <span className="flex-1" />
        <Button
          size="compact-sm"
          radius="xl"
          variant="default"
          disabled={decide.isPending}
          onClick={() => answer(false)}
        >
          {handover ? t("handover.stop") : t("deny")}
        </Button>
        {first.canRemember || onAcceptAll ? (
          <Button.Group>
            <Button size="compact-sm" radius="xl" loading={decide.isPending} onClick={() => answer(true)}>
              {t("approve")}
            </Button>
            <Longer
              several={several}
              remembers={first.canRemember}
              onAcceptAll={onAcceptAll}
              about={{
                title: t(`longer.${about}`, { action }),
                more: about === "noDoubt" ? t("longer.noDoubtAbout") : undefined,
              }}
              service={about === "sameAction" ? first.service : null}
              automation={first.automation}
              busy={decide.isPending}
              onPick={(remember, covers) => answer(true, remember, covers)}
            />
          </Button.Group>
        ) : (
          <Button size="compact-sm" radius="xl" loading={decide.isPending} onClick={() => answer(true)}>
            {handover ? t("handover.done") : t("approve")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** The names of arguments the app has words for; another one is shown as it is. */
export function useShownName() {
  const t = useTranslations("run.approval.fields");
  return (name: string) => (t.has(name) ? t(name) : name.replaceAll("_", " "));
}

/** What an action does: each thing under its name, what is code as code; or its sentence. */
function What({ asked: a }: { asked: Asked }) {
  const t = useTranslations("run.approval");
  const nameOf = useShownName();
  if (a.shown.length === 0)
    return <p className="m-0 whitespace-pre-wrap break-words">{whatIsAsked(a.title, a.summary)}</p>;
  return (
    <div className="flex flex-col gap-1.5">
      {a.shown.map((s, i) =>
        s.name === "note" ? (
          <p key={i} className="m-0 whitespace-pre-wrap break-words text-ink">
            {s.text}
          </p>
        ) : s.code ? (
          <div key={i} className="flex flex-col gap-1">
            <span>{nameOf(s.name)}</span>
            <div className="markdown text-xs">
              <CodeBlock text={s.text} lang={s.code} closed />
            </div>
          </div>
        ) : (
          <p key={i} className="m-0 whitespace-pre-wrap [overflow-wrap:anywhere]">
            {a.shown.length > 1 && <span>{t("named", { name: nameOf(s.name) })} </span>}
            <span className="text-ink">{s.text}</span>
          </p>
        ),
      )}
    </div>
  );
}

const LONGER = [
  { value: "request", icon: IconMessageCheck },
  { value: "hour", icon: IconClock },
  { value: "automation", icon: IconRepeat },
  { value: "automations", icon: IconClockPlay },
  { value: "always", icon: IconInfinity },
] as const;

/** Where an answer counts when an automation asks: its runs, or those of every automation. */
const inRuns = (value: string) => value === "automation" || value === "automations";

/** What a longer answer covers: this action, its connected service, or everything. */
type Covers = "action" | "service" | "everything";

/** The arrow of "Allow": how long the answer counts, and for what. */
function Longer({
  several,
  remembers,
  onAcceptAll,
  about,
  service,
  automation,
  busy,
  onPick,
}: {
  several: boolean;
  /** The answer can count for longer than this time. */
  remembers: boolean;
  /** Accepts everything in this conversation, when it can be from here. */
  onAcceptAll?: () => void;
  /** What a longer answer covers. */
  about: { title: string; more?: string };
  /** The connected service it goes to: everything of it can be allowed too. */
  service: AskedService | null;
  /** The automation that asks, by its name: it can be allowed there alone. */
  automation: string | null;
  /** An answer is on its way. */
  busy: boolean;
  onPick: (remember: Remember, covers: Covers) => void;
}) {
  const t = useTranslations("run.approval.longer");
  const ta = useTranslations("acceptAll");
  type For = Exclude<Remember, "once">;
  type Way = "conversation" | Remember | `${Exclude<Covers, "action">}.${For}`;
  const ways = remembers ? LONGER.filter(({ value }) => automation || !inRuns(value)) : [];
  const where = (value: string) =>
    value === "automations"
      ? t("automationsAbout")
      : value === "automation" && automation
        ? t("automationAbout", { name: automation })
        : undefined;
  return (
    <AnswerMenu<Way>
      label={t("label")}
      busy={busy}
      onPick={(way) => {
        if (way === "conversation") return onAcceptAll?.();
        const [covers, remember] = way.split(".") as [Covers, Remember | undefined];
        if (remember) onPick(remember, covers);
        else onPick(way as Remember, "action");
      }}
      testId="approval-longer"
      // What each group covers is said once, over it.
      answers={[
        {
          value: "once",
          icon: IconCheck,
          name: t(several ? "these" : "once"),
          about: t("onceAbout"),
        },
      ]}
      wider={[
        ...(remembers
          ? [
              {
                title: about.title,
                about: about.more,
                answers: ways.map(({ value, icon }) => ({
                  value,
                  icon,
                  name: t(value),
                  about: value === "always" ? t("alwaysAbout") : where(value),
                })),
              },
            ]
          : []),
        ...(service
          ? [
              {
                title: t("everything", { service: service.name }),
                about: t("everythingAbout", { service: service.name }),
                answers: ways
                  .filter(({ value }) => !inRuns(value) || service.always)
                  .map(({ value, icon }) => ({
                    value: `service.${value}` as const,
                    icon,
                    name: t(value),
                    about:
                      value === "always"
                        ? t(service.always ? "everythingAlways" : "everythingDestroys", {
                            service: service.name,
                          })
                        : where(value),
                    disabled: value === "always" && !service.always,
                  })),
              },
            ]
          : []),
        // Never for good from here: that is the autonomy of the instance.
        ...(remembers
          ? [
              {
                title: t("whatever"),
                about: t("whateverAbout"),
                answers: ways
                  .filter(({ value }) => value === "request" || value === "hour")
                  .map(({ value, icon }) => ({
                    value: `everything.${value}` as const,
                    icon,
                    name: t(value),
                  })),
              },
            ]
          : []),
        // The same as the switch of the message box (ADR-0283).
        ...(onAcceptAll
          ? [
              {
                title: ta("title"),
                about: ta("about"),
                answers: [{ value: "conversation" as const, icon: IconChecks, name: ta("conversation") }],
              },
            ]
          : []),
      ]}
    />
  );
}

/** It keeps asking for addresses because nothing lets it search: what would change that. */
function SearchMissing() {
  const t = useTranslations("run.approval.search");
  const mayChoose = useCan("connections");
  const openSettings = useUi((s) => s.openSettings);
  return (
    <div
      className="flex flex-col items-start gap-1.5 rounded-xl bg-accent/10 px-2.5 py-2"
      data-testid="approval-search-missing"
    >
      <p className="m-0 text-[11px]">
        {t("why")} {!mayChoose && t("askAdmin")}
      </p>
      {mayChoose && (
        <Button
          size="compact-xs"
          radius="xl"
          variant="light"
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          onClick={() => openSettings("services")}
        >
          {t("choose")}
        </Button>
      )}
    </div>
  );
}
