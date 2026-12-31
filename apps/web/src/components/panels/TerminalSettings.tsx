"use client";

import { Button } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useState } from "react";
import { create } from "zustand";
import { installerOf, type TerminalEnd } from "@bragnan/client/serverTerminal";
import { type ServerTerminal, useServer, useServerTerminal } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Command } from "../Copy";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import { TerminalPrompt } from "../terminal/TerminalPrompt";
import { OptionCard } from "./OptionsSettings";
import { Card, PanelSkeleton } from "./ui";

const TerminalView = dynamic(() => import("../terminal/TerminalView").then((m) => m.TerminalView), {
  ssr: false,
  loading: () => <PanelSkeleton rows={4} />,
});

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
    <div className="flex flex-col gap-4">
      <Card id="server-terminal" title={t("title")} intro={t("intro")}>
        <OneTerminal about={about.data} />
      </Card>
      {about.data.state !== "off" && <OptionCard id="terminal" />}
    </div>
  );
}

/** What there is to do now: allow it on the server, or the terminal itself, which asks for a code first. */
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
  const [full, setFull] = useState(false);
  const size = { fill, full, onFull: setFull };
  if (id)
    return (
      <TerminalView
        key={id}
        id={id}
        back={found === id}
        size={size}
        onEnd={(why) => useOpened.setState({ id: null, ended: why })}
      />
    );
  if (about.state === "ready")
    return (
      <TerminalPrompt
        about={about}
        ended={ended}
        size={size}
        onOpen={(opened) => useOpened.setState({ id: opened, ended: null })}
      />
    );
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
