"use client";

import { Button, Checkbox } from "@mantine/core";
import {
  IconAddressBook,
  IconApi,
  IconApps,
  IconBrain,
  IconBrandGithub,
  IconCalendar,
  IconDeviceDesktop,
  IconFiles,
  IconKey,
  IconListCheck,
  IconMail,
  IconMicrophone,
  IconNotes,
  IconPhotoSpark,
  IconPlus,
  IconRepeat,
  IconSearch,
  IconSparkles,
  IconTable,
  IconTarget,
  IconTool,
  IconWorld,
  type Icon,
} from "@tabler/icons-react";
import {
  isPicked,
  pick,
  pickedIds,
  waitingOf,
  type Better as Proposal,
  type Picks,
} from "@bragnan/client/imports";
import { dataState, ofCard, type DataCopy } from "@bragnan/client/copies";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { Alert } from "@/components/Alert";
import { useAskAgentImport, type AgentImport } from "@/lib/api";
import { useCopies } from "@/lib/copies";
import { useUi } from "@/lib/store";
import { Explained, InfoBadge } from "../../Explain";
import { AddApi } from "../ApisSettings";
import { CopyState } from "../tables/CopyState";
import { useNotify } from "../ui";

const LOOK: Record<Proposal["place"], { icon: Icon; color: string }> = {
  calendar: { icon: IconCalendar, color: "red" },
  contacts: { icon: IconAddressBook, color: "pink" },
  mail: { icon: IconMail, color: "blue" },
  tables: { icon: IconTable, color: "green" },
  notes: { icon: IconNotes, color: "yellow" },
  tasks: { icon: IconListCheck, color: "teal" },
  goals: { icon: IconTarget, color: "orange" },
  automations: { icon: IconRepeat, color: "orange" },
  files: { icon: IconFiles, color: "violet" },
  vault: { icon: IconKey, color: "indigo" },
  web_search: { icon: IconSearch, color: "cyan" },
  browser: { icon: IconWorld, color: "cyan" },
  memory: { icon: IconBrain, color: "grape" },
  voice: { icon: IconMicrophone, color: "pink" },
  apis: { icon: IconApi, color: "green" },
  workshop: { icon: IconTool, color: "orange" },
  github: { icon: IconBrandGithub, color: "gray" },
  computers: { icon: IconDeviceDesktop, color: "blue" },
  apps: { icon: IconApps, color: "lime" },
  creation: { icon: IconPhotoSpark, color: "pink" },
};
const STATE_COLOR = {
  chosen: "blue",
  copying: "blue",
  done: "green",
  held: "orange",
  not_done: "yellow",
} as const;

const DATA_COLOR = { works: "green", missing: "yellow", refused: "orange", unanswered: "gray" } as const;

/** Whether what the service holds can come too, and the key it lacks (ADR-0243). */
function Data({ data }: { data: NonNullable<Proposal["data"]> }) {
  const t = useTranslations("agentImports.better.data");
  const openSettings = useUi((s) => s.openSettings);
  const [adding, setAdding] = useState(false);
  const service = data.name;
  const lacks = data.key === "missing" || data.key === "refused";
  return (
    <Alert color={DATA_COLOR[data.key]} variant="light" p="xs" data-testid="import-data">
      <div className="flex flex-col items-start gap-2 text-xs">
        <span>
          <b className="font-semibold">{t(data.key, { service })}</b>
          {data.key === "works" && <> {t("worksInfo", { service })}</>}
          {data.key === "missing" && <> {t("missingInfo")}</>}
        </span>
        {lacks && (
          <Explained info={t("addInfo", { service })}>
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconPlus size={14} aria-hidden="true" />}
              onClick={() => (data.connected ? openSettings("apis") : setAdding(true))}
            >
              {t("add")}
            </Button>
          </Explained>
        )}
      </div>
      {adding && (
        <AddApi
          opened
          start={{ service: data.service, name: service, changes: false }}
          onClose={() => setAdding(false)}
        />
      )}
    </Alert>
  );
}

/** One thing Bragnan would do itself: what it takes the place of, what changes, what to know first, and a box. */
function Card({
  proposal: p,
  copies,
  ticked,
  onTick,
}: {
  proposal: Proposal;
  /** Of its data, once they are started. */
  copies: DataCopy[];
  /** Null when there is nothing to choose any more. */
  ticked: boolean | null;
  onTick: (on: boolean) => void;
}) {
  const t = useTranslations("agentImports.better");
  const { icon: Mark, color } = LOOK[p.place];
  const tint = ticked === false ? "var(--muted)" : `var(--mantine-color-${color}-filled)`;
  const state = dataState(copies) ?? (p.state === "proposed" ? null : p.state);
  return (
    <li
      data-testid={`import-better-${p.id}`}
      className={`flex min-w-0 flex-col gap-2 rounded-2xl border bg-surface p-3 transition-colors ${
        ticked ? "border-accent" : ticked === false ? "border-dashed border-line" : "border-line"
      }`}
    >
      <div className="flex items-start gap-2.5">
        <span
          className="flex size-9 shrink-0 items-center justify-center rounded-xl"
          style={{ color: tint, background: `color-mix(in srgb, ${tint} 16%, transparent)` }}
        >
          <Mark size={20} aria-hidden="true" />
        </span>
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="text-[13px] font-medium">{t(`places.${p.place}`)}</span>
          <small className="text-[11px] text-muted [overflow-wrap:anywhere]" dir="auto">
            {t("insteadOf", { what: p.instead_of })}
          </small>
        </span>
        {state ? (
          <InfoBadge info={t(`stateInfo.${state}`)} color={STATE_COLOR[state]} variant="light">
            {t(`state.${state}`)}
          </InfoBadge>
        ) : (
          p.advised && (
            <InfoBadge info={t("advisedInfo")} color="violet" variant="light">
              {t("advised")}
            </InfoBadge>
          )
        )}
        {ticked !== null && (
          <Checkbox
            size="sm"
            className="mt-0.5"
            checked={ticked}
            onChange={(e) => onTick(e.currentTarget.checked)}
            aria-label={t("tick", { title: p.title })}
          />
        )}
      </div>
      <b className="text-sm font-semibold text-ink [overflow-wrap:anywhere]" dir="auto">
        {p.title}
      </b>
      <p className="m-0 text-[13px] text-muted [overflow-wrap:anywhere]" dir="auto">
        {p.what}
      </p>
      {p.note && p.state !== "done" && (
        <Alert color={p.note.warning ? "yellow" : "blue"} variant="light" p="xs" className="mt-auto">
          <span className="text-xs [overflow-wrap:anywhere]" dir="auto">
            {p.note.text}
          </span>
        </Alert>
      )}
      {p.data && copies.length === 0 && p.state !== "done" && <Data data={p.data} />}
      {copies.map((c) => (
        <CopyState key={c.id} of={c} opens />
      ))}
      {p.outcome && (
        <Alert color={p.state === "done" ? "green" : "yellow"} variant="light" p="xs" className="mt-auto">
          <span className="text-xs [overflow-wrap:anywhere]" dir="auto">
            {p.outcome}
          </span>
        </Alert>
      )}
    </li>
  );
}

function Cards({
  item,
  proposals,
  ticked,
  onTick,
}: {
  item: string;
  proposals: Proposal[];
  ticked: (p: Proposal) => boolean | null;
  onTick: (p: Proposal, on: boolean) => void;
}) {
  const copies = useCopies().data;
  return (
    <ul className="m-0 grid list-none gap-3 p-0 sm:grid-cols-2">
      {proposals.map((p) => (
        <Card
          key={p.id}
          proposal={p}
          copies={ofCard(copies, item, p.id)}
          ticked={ticked(p)}
          onTick={(on) => onTick(p, on)}
        />
      ))}
    </ul>
  );
}

function Head({ about }: { about: string }) {
  const t = useTranslations("agentImports.better");
  return (
    <div className="flex flex-col gap-1">
      <h4 className="m-0 flex items-center gap-2 text-[13px] font-semibold">
        <IconSparkles size={16} className="text-accent" aria-hidden="true" />
        {t("title")}
      </h4>
      <p className="m-0 text-xs text-muted">{about}</p>
    </div>
  );
}

/** Before the import: what is ticked is done with the rest of the work. */
export function BetterBefore({
  item,
  proposals,
  ticked,
  onTick,
}: {
  item: AgentImport;
  proposals: Proposal[];
  ticked: (p: Proposal) => boolean;
  onTick: (p: Proposal, on: boolean) => void;
}) {
  const t = useTranslations("agentImports.better");
  if (proposals.length === 0) return null;
  return (
    <section aria-label={t("title")} data-testid="import-better" className="flex flex-col gap-3">
      <Head about={t("intro")} />
      <Cards item={item.id} proposals={proposals} ticked={ticked} onTick={onTick} />
    </section>
  );
}

/** Once it is done: what became of each, and those that can still be asked for. */
export function BetterAfter({ item, offered }: { item: AgentImport; offered: boolean }) {
  const t = useTranslations("agentImports.better");
  const notify = useNotify();
  const ask = useAskAgentImport();
  const [picks, setPicks] = useState<Picks>({});
  // Nothing is ticked by itself any more: they had the choice before.
  const waiting = (offered && !item.busy ? waitingOf(item) : []).map((p) => ({ ...p, advised: false }));
  const chosen = waiting.filter((p) => isPicked(picks, p));
  if (item.proposals.length === 0) return null;
  return (
    <section aria-label={t("title")} data-testid="import-better" className="flex flex-col gap-3">
      <Head about={t(waiting.length > 0 ? "introMore" : "introAfter")} />
      <Cards
        item={item.id}
        proposals={item.proposals}
        ticked={(p) => {
          const open = waiting.find((w) => w.id === p.id);
          return open ? isPicked(picks, open) : null;
        }}
        onTick={(p, on) => setPicks((now) => pick(now, p, on))}
      />
      {chosen.length > 0 && (
        <Explained info={t("doInfo")}>
          <Button
            size="xs"
            className="self-start"
            leftSection={<IconSparkles size={14} aria-hidden="true" />}
            loading={ask.isPending}
            onClick={() =>
              ask.mutate(
                {
                  id: item.id,
                  text: t("ask", { list: chosen.map((p) => p.title).join(", ") }),
                  proposals: pickedIds(waiting, picks),
                },
                { onSuccess: () => setPicks({}), onError: notify.error },
              )
            }
          >
            {t("do", { count: chosen.length })}
          </Button>
        </Explained>
      )}
    </section>
  );
}
