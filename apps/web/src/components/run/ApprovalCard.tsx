"use client";

import { Anchor, Button, Menu, Tooltip } from "@mantine/core";
import {
  IconBrowser,
  IconCheck,
  IconChevronDown,
  IconClock,
  IconInfinity,
  IconMessageCheck,
  IconSearch,
  IconShieldQuestion,
} from "@tabler/icons-react";
import { whatIsAsked, type Shown } from "@bragnan/client/asked";
import type { ServerAsks } from "@bragnan/client/question";
import { useTranslations } from "next-intl";
import { useId, useState, type ReactNode } from "react";
import { useCan } from "@/lib/access";
import { useDecideApproval, type Remember } from "@/lib/api";
import { useFades } from "@/lib/fades";
import { useUi } from "@/lib/store";
import { useToolTitle } from "@/lib/tools";
import { CodeBlock } from "../answer/CodeBlock";
import { InfoBadge } from "../Explain";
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
  /** What a connected service asks, instead of an approval. */
  question: ServerAsks | null;
  reason: string | null;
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
  children,
}: {
  /** Asked at the same time, the oldest first: never empty. */
  asked: readonly [Asked, ...Asked[]];
  onLive?: () => void;
  children?: ReactNode;
}) {
  const t = useTranslations("run.approval");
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
  const answer = (approve: boolean, remember: Remember = "once") =>
    decide.mutate({ id: first.id, approve, remember, all: several }, { onError: notify.error });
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
          info={t(`riskInfo.${first.risk}`)}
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
      {first.reason && (
        <p className="m-0 text-[11px] text-muted" data-testid="approval-outside-content">
          {t(first.reason === "unknown_address" ? "unknownAddress" : "outsideContent")}
        </p>
      )}
      {asked.some((a) => a.searchMissing) && <SearchMissing />}
      {handover && (
        <div className="flex flex-wrap items-center gap-2">
          <Button size="compact-sm" leftSection={<IconBrowser size={16} />} onClick={onLive}>
            {t("handover.open")}
          </Button>
          <p className="m-0 text-[11px] text-muted">{t("handover.hint")}</p>
        </div>
      )}
      {/* Not beside a yes that holds for the whole request, which says how long. */}
      {first.risk === "critical" && !first.shown.some((s) => s.name === "for_minutes") && (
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
        {first.canRemember ? (
          <Button.Group>
            <Button size="compact-sm" radius="xl" loading={decide.isPending} onClick={() => answer(true)}>
              {t("approve")}
            </Button>
            <Longer
              several={several}
              about={
                first.reason === "unknown_address"
                  ? t("longer.anyAddress")
                  : t("longer.sameAction", { action })
              }
              busy={decide.isPending}
              onPick={(remember) => answer(true, remember)}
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
  { value: "once", icon: IconCheck },
  { value: "request", icon: IconMessageCheck },
  { value: "hour", icon: IconClock },
  { value: "always", icon: IconInfinity },
] as const;

/** The arrow of "Allow": how long the answer counts, and for what. */
function Longer({
  several,
  about,
  busy,
  onPick,
}: {
  several: boolean;
  /** What a longer answer covers. */
  about: string;
  /** An answer is on its way. */
  busy: boolean;
  onPick: (remember: Remember) => void;
}) {
  const t = useTranslations("run.approval.longer");
  const [open, setOpen] = useState(false);
  return (
    <Menu position="bottom-end" withinPortal width={270} opened={open} onChange={setOpen}>
      <Tooltip label={t("label")} disabled={open}>
        <Menu.Target>
          <Button
            size="compact-sm"
            radius="xl"
            px={6}
            disabled={busy}
            aria-label={t("label")}
            style={{
              borderInlineStart: "1px solid color-mix(in srgb, var(--mantine-color-white) 45%, transparent)",
            }}
          >
            <IconChevronDown size={14} stroke={2} aria-hidden="true" />
          </Button>
        </Menu.Target>
      </Tooltip>
      <Menu.Dropdown data-testid="approval-longer">
        {LONGER.map(({ value, icon: Icon }) => (
          <Menu.Item
            key={value}
            leftSection={<Icon size={16} aria-hidden="true" />}
            onClick={() => onPick(value)}
          >
            <span className="flex flex-col" data-explained>
              <span>{t(value === "once" && several ? "these" : value)}</span>
              <span className="text-[11px] text-muted">
                {value === "once"
                  ? t("onceAbout")
                  : value === "always"
                    ? `${about} ${t("alwaysAbout")}`
                    : about}
              </span>
            </span>
          </Menu.Item>
        ))}
      </Menu.Dropdown>
    </Menu>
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
