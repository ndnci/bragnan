"use client";

import { Button, TextInput } from "@mantine/core";
import { IconRefresh, IconTerminal2 } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { type FormEvent, useState } from "react";
import { create } from "zustand";
import { installerOf, type TerminalEnd } from "@bragnan/client/serverTerminal";
import { ApiError } from "@bragnan/sdk";
import { type ServerTerminal, useOpenServerTerminal, useServer, useServerTerminal } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Command } from "../Copy";
import { DisabledReason, Explained } from "../Explain";
import { Notice } from "../Notice";
import { Card, PanelSkeleton } from "./ui";

const TerminalView = dynamic(() => import("../terminal/TerminalView").then((m) => m.TerminalView), {
  ssr: false,
  loading: () => <PanelSkeleton rows={4} />,
});

const DIGITS = 6;
/** What the terminal is opened with: its own size is told as soon as it is on screen. */
const FIRST = { cols: 80, rows: 24 };

/** The one this page opened: it goes on for a moment without a screen, so that coming back finds it again. */
const useOpened = create<{ id: string | null; ended: TerminalEnd | null }>(() => ({ id: null, ended: null }));

/** Administration → Terminal (ADR-0263). */
export function TerminalSettings() {
  const t = useTranslations("serverTerminal");
  const tc = useTranslations();
  const about = useServerTerminal();
  if (about.isPending) return <PanelSkeleton />;
  if (!about.data) return <Notice>{errorMessage(about.error, tc)}</Notice>;
  return (
    <Card id="server-terminal" title={t("title")} intro={t("intro")}>
      <OneTerminal about={about.data} />
    </Card>
  );
}

/** What there is to do now: allow it on the server, give a code, or type in it. */
export function OneTerminal({
  about,
  fill,
}: {
  about: ServerTerminal;
  /** It takes the height there is: in a widget. */
  fill?: boolean;
}) {
  const { id, ended } = useOpened();
  // Whether it was open before this was on screen.
  const [found] = useState(id);
  if (id)
    return (
      <TerminalView
        key={id}
        id={id}
        back={found === id}
        fill={fill}
        onEnd={(why) => useOpened.setState({ id: null, ended: why })}
      />
    );
  if (about.state === "ready") return <WithCode wait={about.wait} ended={ended} />;
  return <NotHere state={about.state} />;
}

function NotHere({ state }: { state: Exclude<ServerTerminal["state"], "ready"> }) {
  const t = useTranslations("serverTerminal");
  const server = useServer();
  const script = installerOf(server.data?.status);
  if (state === "not_allowed") return <ToAllow command={`${script} terminal on`} />;
  return (
    <div className="flex flex-col gap-3">
      <Notice tone="warn">{t(state)}</Notice>
      {state === "no_manager" && <Command>./install.sh install --manager</Command>}
      {state === "silent" && <Command>{`${script} status`}</Command>}
    </div>
  );
}

/** The one step that is not done from here. */
function ToAllow({ command }: { command: string }) {
  const t = useTranslations("serverTerminal");
  const tips = useTranslations("tips.serverTerminal");
  const about = useServerTerminal();
  const [asked, setAsked] = useState(false);
  return (
    <div className="flex flex-col gap-3 text-sm">
      <h4 className="m-0 text-sm font-semibold">{t("allow.title")}</h4>
      <p className="m-0">{t("allow.why")}</p>
      <ol className="m-0 list-decimal space-y-3 ps-5">
        <li>
          <p className="m-0 mb-1.5">{t("allow.run")}</p>
          <Command>{command}</Command>
        </li>
        <li>{t("allow.scan")}</li>
      </ol>
      <Explained info={tips("again")}>
        <Button
          className="self-start"
          leftSection={<IconRefresh size={16} aria-hidden="true" />}
          loading={about.isFetching}
          onClick={() => void about.refetch().then(() => setAsked(true))}
        >
          {t("allow.again")}
        </Button>
      </Explained>
      {asked && !about.isFetching && (
        <Notice tone="warn" role="status">
          {t("allow.notYet")}
        </Notice>
      )}
    </div>
  );
}

function WithCode({ wait, ended }: { wait: number; ended: TerminalEnd | null }) {
  const t = useTranslations("serverTerminal");
  const tips = useTranslations("tips.serverTerminal");
  const tc = useTranslations();
  const open = useOpenServerTerminal();
  const [code, setCode] = useState("");
  const [wrong, setWrong] = useState(false);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    useOpened.setState({ ended: null });
    open.mutate(
      { code, ...FIRST },
      {
        onSuccess: ({ id }) => useOpened.setState({ id, ended: null }),
        onError: (e) => {
          setCode("");
          setWrong(e instanceof ApiError && e.fields.some((f) => f.field === "code"));
        },
      },
    );
  };
  const said = () => {
    const e = open.error;
    if (!e || wrong) return null;
    if (e instanceof ApiError && e.status === 429) return t("waitLater");
    if (e instanceof ApiError && e.fields.some((f) => f.code === "too_many")) return t("tooMany");
    return errorMessage(e, tc);
  };
  const problem = wait > 0 ? t("wait", { minutes: Math.ceil(wait / 60) }) : said();

  return (
    <form onSubmit={submit} className="flex flex-col gap-3">
      {ended && (
        <Notice tone={ended === "left" || ended === "closed" ? "ok" : "warn"} role="status">
          {t(`ended.${ended}`)}
        </Notice>
      )}
      <TextInput
        className="max-w-sm"
        label={t("code")}
        description={t("codeAbout")}
        inputMode="numeric"
        autoComplete="one-time-code"
        required
        value={code}
        onChange={(e) => {
          setWrong(false);
          setCode(e.currentTarget.value.replace(/\D/g, "").slice(0, DIGITS));
        }}
        error={wrong ? t("wrong") : undefined}
      />
      {problem && <Notice role="alert">{problem}</Notice>}
      <DisabledReason
        className="self-start"
        reason={wait > 0 ? problem : code.length === DIGITS ? null : tc("security.codeNeeds")}
        info={tips("open")}
      >
        <Button
          type="submit"
          leftSection={<IconTerminal2 size={16} aria-hidden="true" />}
          loading={open.isPending}
          disabled={code.length !== DIGITS || wait > 0}
        >
          {t(ended ? "again" : "open")}
        </Button>
      </DisabledReason>
      <p className="m-0 text-xs text-muted">{t("rules")}</p>
    </form>
  );
}
