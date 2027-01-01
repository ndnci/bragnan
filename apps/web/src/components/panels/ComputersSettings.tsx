"use client";

import { actOf, inSite } from "@bragnan/client/acts";
import { Button, SegmentedControl, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArrowLeft,
  IconCode,
  IconChevronRight,
  IconDeviceDesktop,
  IconEye,
  IconFolder,
  IconMouse,
  IconPlugConnectedX,
  IconPlus,
  IconTerminal2,
  IconWorld,
  IconWorldWww,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useState, type FormEvent } from "react";
import { useCan, useOffered } from "@/lib/access";
import {
  useCancelPairing,
  useComputerOrders,
  useComputers,
  useCreatePairing,
  useDisconnectComputer,
  useSessions,
  type Computer,
  type ComputerOrder,
  type NewDevicePairing,
} from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { errorMessage } from "@/lib/errors";
import { usePanelRoute, useUi } from "@/lib/store";
import { useThisComputer } from "@/lib/thisComputer";
import { useRelativeTime } from "@/lib/time";
import { AskAdministrators } from "../AskAdministrators";
import { DisabledReason, GuideLink, InfoBadge } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Waiting } from "./DevicePairing";
import { Card, Empty, ListSkeleton, PanelSkeleton, useNotify } from "./ui";

/** What a computer allows, on one line. */
function onALine(rights: Computer["rights"], t: ReturnType<typeof useTranslations<"computers">>) {
  if (rights.sites?.length) return t("allowsSites", { count: rights.sites.length });
  const [folders, programs] = [rights.folders.length, rights.programs.length];
  const said = [
    folders + programs > 0 && t("allows", { folders, programs }),
    rights.agents?.length && t("allowsAgents", { count: rights.agents.length }),
    rights.screen && t("allowsScreen"),
    rights.hands && t("allowsHands"),
  ];
  return said.filter(Boolean).join(" · ") || t("nothingAllowed");
}

/** My Bragnan → My computers (ADR-0144): what each one allows, chosen there, and what was done there. */
export function ComputersSettings() {
  const { entry } = usePanelRoute("account");
  const go = useUi((s) => s.go);
  const open = (id?: string) => go({ panel: "account", section: "computers", entry: id });
  return entry ? <Details key={entry} id={entry} onBack={() => open()} /> : <List onOpen={open} />;
}

function List({ onOpen }: { onOpen: (id: string) => void }) {
  const t = useTranslations("computers");
  const tc = useTranslations();
  const allowed = useCan("connect");
  const all = useComputers();
  const sessions = useSessions();
  const here = useThisComputer()?.id;
  const [adding, setAdding] = useState(false);

  if (all.isPending) return <PanelSkeleton />;
  if (all.isError) return <Alert color="red">{errorMessage(all.error, tc)}</Alert>;
  const working = new Set(all.data.map((c) => c.device_id));
  const off = (sessions.data ?? []).filter((s) => s.kind === "desktop" && !working.has(s.id));
  return (
    <Card
      id="computers"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={allowed ? null : tc("errors.forbidden")}>
          <Button
            size="compact-sm"
            disabled={!allowed}
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setAdding(true)}
          >
            {t("connect")}
          </Button>
        </DisabledReason>
      }
    >
      {all.data.length + off.length === 0 && <Empty>{t("none")}</Empty>}
      {all.data.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {all.data.map((c) => {
            const Mark = isBrowser(c) ? IconWorldWww : IconDeviceDesktop;
            return (
              <li key={c.id}>
                <button
                  type="button"
                  onClick={() => onOpen(c.id)}
                  className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-transparent px-3 py-2 text-start text-inherit"
                >
                  <Mark size={20} className="mt-0.5 self-start shrink-0 text-accent" aria-hidden="true" />
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-medium [overflow-wrap:anywhere]">
                      {c.name ?? t("unnamed")}
                    </span>
                    <span className="block text-xs text-muted">{onALine(c.rights, t)}</span>
                  </span>
                  {here && c.device_id === here && <Here />}
                  <State computer={c} />
                  <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {off.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("off.list")}>
          {off.map((s) => (
            <li key={s.id} className="flex items-start gap-3 rounded-xl border border-line px-3 py-2">
              <IconDeviceDesktop size={20} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
              <span className="min-w-0 flex-1">
                <span className="flex items-start justify-between gap-3">
                  <span className="min-w-0 text-sm font-medium [overflow-wrap:anywhere]">
                    {s.device_name ?? t("unnamed")}
                  </span>
                  <span className="flex shrink-0 flex-wrap items-center justify-end gap-2">
                    {s.id === here && <Here />}
                    <InfoBadge info={t("off.stateInfo")} variant="light" color="gray">
                      {t("off.state")}
                    </InfoBadge>
                  </span>
                </span>
                <span className="mt-0.5 block text-xs text-muted">{t("off.how")}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
      <p className="m-0 text-xs text-muted">{t("limit")}</p>
      <GuideLink page="docs/guide/computers" />
      <Connect opened={adding} onClose={() => setAdding(false)} />
    </Card>
  );
}

/** The computer this page is on: nothing is left to download for it. */
function Here() {
  const t = useTranslations("computers.here");
  return (
    <InfoBadge info={t("info")} variant="light" className="shrink-0">
      {t("badge")}
    </InfoBadge>
  );
}

/** A browser with the extension (ADR-0169): it has sites, and nothing else. */
const isBrowser = (c: Computer) => c.system === "browser";

function State({ computer: c }: { computer: Computer }) {
  const t = useTranslations("computers.state");
  const state = !c.there ? "away" : c.paused ? "paused" : "there";
  return (
    <InfoBadge
      info={t(`${state}Info`)}
      variant="light"
      color={{ there: "green", paused: "yellow", away: "gray" }[state]}
      className="shrink-0"
    >
      {t(state)}
    </InfoBadge>
  );
}

function Details({ id, onBack }: { id: string; onBack: () => void }) {
  const t = useTranslations("computers");
  const tc = useTranslations();
  const all = useComputers();
  const computer = all.data?.find((c) => c.id === id);
  return (
    <div className="flex flex-col gap-4">
      <Button
        variant="subtle"
        size="compact-sm"
        className="self-start"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onBack}
      >
        {t("all")}
      </Button>
      {all.isPending ? (
        <PanelSkeleton />
      ) : all.isError ? (
        <Alert color="red">{errorMessage(all.error, tc)}</Alert>
      ) : computer ? (
        <One computer={computer} onGone={onBack} />
      ) : (
        <Empty>{t("gone")}</Empty>
      )}
    </div>
  );
}

const SYSTEMS: Record<string, string> = { linux: "Linux", macos: "macOS", windows: "Windows" };

function One({ computer: c, onGone }: { computer: Computer; onGone: () => void }) {
  const t = useTranslations("computers");
  const when = useRelativeTime();
  const notify = useNotify();
  const disconnect = useDisconnectComputer();
  const name = c.name ?? t("unnamed");
  // Of a browser, what it says of itself: "Chrome 148".
  const system = isBrowser(c) ? c.version || t("browser") : SYSTEMS[c.system];
  const ask = async () => {
    if (!(await confirmAction({ message: t("disconnectAsk", { name }), confirmLabel: t("disconnect") })))
      return;
    disconnect.mutate(c.id, {
      onSuccess: () => {
        notify.saved(t("disconnected", { name }));
        onGone();
      },
      onError: notify.error,
    });
  };
  return (
    <>
      <Card
        id="computer"
        title={name}
        badge={<State computer={c} />}
        intro={[system, c.there ? null : t("seen", { date: when(c.seen_at) })].filter(Boolean).join(" · ")}
        actions={
          <Button
            size="compact-sm"
            variant="light"
            color="red"
            loading={disconnect.isPending}
            leftSection={<IconPlugConnectedX size={14} aria-hidden="true" />}
            onClick={() => void ask()}
          >
            {t("disconnect")}
          </Button>
        }
      >
        <Rights computer={c} />
      </Card>
      <History id={c.id} />
    </>
  );
}

function Rights({ computer: c }: { computer: Computer }) {
  const t = useTranslations("computers");
  const { folders, programs, screen, hands, agents = [], sites = [] } = c.rights;
  const browser = isBrowser(c);
  return (
    <div className="flex flex-col gap-3">
      <h4 className="m-0 text-[13px] font-semibold">{t("allowed")}</h4>
      {folders.length + programs.length + agents.length + sites.length === 0 && !screen ? (
        <Empty>{t(browser ? "noSiteHelp" : "nothingAllowedHelp")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("allowed")}>
          {folders.map((f) => (
            <Right
              key={`f:${f.path}`}
              icon={IconFolder}
              path={f.path}
              what={t(f.write ? "folderWrite" : "folderRead")}
              ask={t(`ask.${f.ask}`)}
            />
          ))}
          {programs.map((p) => (
            <Right
              key={`p:${p.path}`}
              icon={IconTerminal2}
              path={p.path}
              what={t("program")}
              ask={t(`ask.${p.ask}`)}
            />
          ))}
          {agents.map((a) => (
            <Right
              key={`a:${a.id}`}
              icon={IconCode}
              what={t("codingAgent", { name: a.name ?? a.id })}
              ask={`${t(`ask.${a.ask}`)} · ${t(a.commands ? "commandsAlone" : "commandsAsked")}`}
            />
          ))}
          {sites.map((s) => (
            <Right
              key={`s:${s.name}`}
              icon={IconWorld}
              path={s.name}
              what={t(s.write ? "siteWrite" : "siteRead")}
              ask={t(`askSite.${s.ask}`)}
            />
          ))}
          {screen && (
            <Right
              icon={IconEye}
              what={t("screen")}
              ask={t(screen === "never" ? "ask.never" : `askOnce.${screen}`)}
            />
          )}
          {hands && (
            <Right
              icon={IconMouse}
              what={t("hands")}
              ask={t(hands === "never" ? "ask.never" : `askOnce.${hands}`)}
            />
          )}
        </ul>
      )}
      <p className="m-0 text-xs text-muted">{t(browser ? "chosenInBrowser" : "chosenThere")}</p>
    </div>
  );
}

/** Read from left to right, and placed where the lines of the page begin. */
function Path({ children }: { children: string }) {
  return (
    <span className="block font-mono text-xs [overflow-wrap:anywhere]">
      <bdi>{children}</bdi>
    </span>
  );
}

function Right({
  icon: Icon,
  path,
  what,
  ask,
}: {
  icon: typeof IconFolder;
  path?: string;
  what: string;
  ask: string;
}) {
  return (
    <li className="flex items-start gap-3 rounded-xl border border-line px-3 py-2">
      <Icon size={16} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
      <span className="min-w-0">
        {path ? <Path>{path}</Path> : <span className="block text-sm">{what}</span>}
        <span className="block text-xs text-muted">{path ? `${what} · ${ask}` : ask}</span>
      </span>
    </li>
  );
}

const LIT: Record<string, string> = { done: "green", failed: "red" };

function History({ id }: { id: string }) {
  const t = useTranslations("computers");
  const tc = useTranslations();
  const orders = useComputerOrders(id);
  return (
    <Card id="computer-history" title={t("history")} intro={t("historyIntro")}>
      {orders.isPending ? (
        <ListSkeleton />
      ) : orders.isError ? (
        <Alert color="red">{errorMessage(orders.error, tc)}</Alert>
      ) : orders.data.length === 0 ? (
        <Empty>{t("historyNone")}</Empty>
      ) : (
        <ul className="m-0 list-none divide-y divide-line p-0" aria-label={t("history")}>
          {orders.data.map((o) => (
            <Order key={o.id} order={o} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function Order({ order: o }: { order: ComputerOrder }) {
  const t = useTranslations("computers");
  const when = useRelativeTime();
  const go = useUi((s) => s.go);
  const outcome = o.outcome ?? "working";
  const page = ["open", "page", "use"].includes(o.kind) ? inSite(o.about) : null;
  const act = o.kind === "act" ? actOf(o.about) : o.kind === "use" && page ? actOf(page.rest) : null;
  return (
    <li className="flex flex-wrap items-start justify-between gap-2 py-2">
      <span className="min-w-0 flex-[1_1_260px]">
        <span className="block text-[13px]">{t.has(`did.${o.kind}`) ? t(`did.${o.kind}`) : o.kind}</span>
        {page && <Path>{o.kind === "open" ? page.rest : page.site}</Path>}
        {act ? (
          <span className="block text-xs [overflow-wrap:anywhere]">{t(`acts.${act.kind}`, { ...act })}</span>
        ) : (
          !page && o.about && <Path>{o.about}</Path>
        )}
        <span className="block text-xs text-muted">
          {when(o.created_at)}
          {o.approved && ` · ${t("approved")}`}
        </span>
      </span>
      <span className="flex items-center gap-2">
        {o.run_id && (
          <Button size="compact-xs" variant="subtle" onClick={() => go({ panel: null, request: o.run_id! })}>
            {t("openRequest")}
          </Button>
        )}
        <InfoBadge variant="light" color={LIT[outcome] ?? "gray"} info={t(`outcomesInfo.${outcome}`)}>
          {t(`outcomes.${outcome}`)}
        </InfoBadge>
      </span>
    </li>
  );
}

type Way = "desktop" | "terminal" | "browser";

/** The ways to connect one: the desktop app, the program alone (also for a server), or a browser with the extension. */
function Connect({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const t = useTranslations("computers");
  const [created, setCreated] = useState<NewDevicePairing | null>(null);
  const [live, setLive] = useState(false);
  const cancel = useCancelPairing();
  const ended = useCallback(() => setLive(false), []);
  const close = () => {
    onClose();
    // The code leaves the screen: nobody can use it any more.
    if (created && live) cancel.mutate(created.pairing.id);
    setCreated(null);
    setLive(false);
  };
  return (
    <FormModal opened={opened} onClose={close} title={t("connect")} guarded={live}>
      {created ? (
        <Waiting created={created} onEnded={ended} onClose={close} paired={t("connected")} />
      ) : (
        <Ways
          onCancel={close}
          onCreated={(c) => {
            setCreated(c);
            setLive(true);
          }}
        />
      )}
    </FormModal>
  );
}

const GUIDES = {
  desktop: "docs/guide/desktop#install-it",
  terminal: "docs/guide/terminal#install-it",
  browser: "docs/guide/browser#connect-it",
} as const;

function Ways({ onCancel, onCreated }: { onCancel: () => void; onCreated: (c: NewDevicePairing) => void }) {
  const t = useTranslations("computers");
  const tc = useTranslations();
  const create = useCreatePairing();
  const [way, setWay] = useState<Way>("desktop");
  const [label, setLabel] = useState("");
  const browsers = useOffered("your_browser");
  const here = useThisComputer();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate({ kind: "computer", label: label.trim() || null }, { onSuccess: onCreated });
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("connect")}>
      <SegmentedControl
        size="xs"
        value={way}
        onChange={(v) => setWay(v as Way)}
        aria-label={t("way")}
        data={(["desktop", "terminal", "browser"] as const).map((w) => ({ value: w, label: t(`ways.${w}`) }))}
      />
      {way === "desktop" && here && (
        <Alert variant="light" color="teal">
          {here.device_name ? t("here.already", { name: here.device_name }) : t("here.alreadyUnnamed")}
        </Alert>
      )}
      <p className="m-0 text-sm text-ink">{t(`waysHelp.${way}`)}</p>
      {way === "browser" && !browsers && (
        <Alert color="yellow">
          <div className="flex flex-col items-start gap-2">
            {t("browserOff")}
            <AskAdministrators feature="your_browser" />
          </div>
        </Alert>
      )}
      <GuideLink page={GUIDES[way]} />
      {way === "terminal" && (
        <TextInput
          label={tc("pairing.label")}
          description={tc("pairing.labelHelp")}
          maxLength={120}
          value={label}
          onChange={(e) => setLabel(e.currentTarget.value)}
        />
      )}
      {create.error && (
        <Alert color="red" variant="light">
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onCancel}>
        {way === "terminal" && (
          <Button type="submit" loading={create.isPending}>
            {tc("pairing.create")}
          </Button>
        )}
      </FormActions>
    </form>
  );
}
