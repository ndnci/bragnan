"use client";

import { appPlace } from "@bragnan/client/answerApp";
import { Button, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useElementSize } from "@mantine/hooks";
import { IconPlugConnected, IconSparkles } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { useAppPage, type AppPageConnection } from "@/lib/api";
import { useUi } from "@/lib/store";
import { AnswerValues } from "@/components/answer/context";
import { Markdown } from "@/components/Markdown";
import { PanelSkeleton } from "../ui";
import { AppConnections } from "./AppConnections";
import { PageFailure } from "./StorePicture";
import { localized } from "./text";

/** An API of a page through which nothing goes for now. */
const lacks = (c: AppPageConnection) => !c.chosen || c.chosen.problem;

/**
 * The page of an app made from an answer (ADR-0139): drawn like the answer it was, its views reading and
 * sending through the connections its person chose. What it says to the assistant is put in the composer,
 * to be read before it is sent: an app may come from somebody else.
 */
export function AppPageView({ appId, name }: { appId: string; name: string }) {
  const t = useTranslations("apps.connect");
  const page = useAppPage(appId);
  const ask = useUi((s) => s.draftRequest);
  const [settingUp, setSettingUp] = useState(false);
  if (page.isError)
    return (
      <PageFailure
        error={page.error}
        gone={t("gone")}
        retrying={page.isFetching}
        onRetry={() => void page.refetch()}
      />
    );
  if (!page.data) return <PanelSkeleton rows={4} />;
  const { connections, markdown } = page.data;
  const missing = connections.filter(lacks);
  return (
    <div className="flex flex-col gap-4">
      {connections.length > 0 && (
        <Setup
          appId={appId}
          name={name}
          connections={connections}
          missing={missing}
          onSetUp={() => setSettingUp(true)}
        />
      )}
      <article aria-label={name} className="app-page">
        <AnswerValues id={appPlace(appId)} ask={(text) => ask(text)} asking={false} written over>
          <Markdown views source={markdown} className="answer-text" />
        </AnswerValues>
      </article>
      {settingUp && (
        <AppConnections
          appId={appId}
          name={name}
          connections={connections}
          onClose={() => setSettingUp(false)}
        />
      )}
    </div>
  );
}

/** What the app still needs, or the way to change what it goes through. */
function Setup({
  appId,
  name,
  connections,
  missing,
  onSetUp,
}: {
  appId: string;
  name: string;
  connections: AppPageConnection[];
  missing: AppPageConnection[];
  onSetUp: () => void;
}) {
  const t = useTranslations("apps.connect");
  const locale = useLocale();
  const titles = (list: AppPageConnection[]) =>
    new Intl.ListFormat(locale, { type: "conjunction" }).format(list.map((c) => localized(c.title, locale)));
  const buttons = <SetupButtons appId={appId} name={name} onSetUp={onSetUp} main={missing.length > 0} />;
  if (missing.length === 0)
    return (
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
        <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
          {t("through", {
            connections: new Intl.ListFormat(locale, { type: "conjunction" }).format(
              connections.map((c) => c.chosen?.name ?? c.name),
            ),
          })}
        </span>
        {buttons}
      </div>
    );
  return (
    <Alert color="accent" variant="light" icon={<IconPlugConnected size={18} aria-hidden="true" />}>
      <div className="flex flex-col gap-3">
        <p className="m-0 text-sm">{t("missing", { name, apis: titles(missing) })}</p>
        {buttons}
      </div>
    </Alert>
  );
}

/** The same two buttons on the screen of the app, beside those that open it or turn it off. */
export function AppSetup({ appId, name }: { appId: string; name: string }) {
  const page = useAppPage(appId);
  const [open, setOpen] = useState(false);
  if (!page.data) return null;
  return (
    <>
      <SetupButtons appId={appId} name={name} main={false} onSetUp={() => setOpen(true)} />
      {open && (
        <AppConnections
          appId={appId}
          name={name}
          connections={page.data.connections}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}

/** Both ways to set an app up. Where their names do not fit side by side, icons, with their names on them. */
export function SetupButtons({
  appId,
  name,
  main,
  onSetUp,
}: {
  appId: string;
  name: string;
  /** The app does nothing without it: the first button stands out. */
  main: boolean;
  onSetUp: () => void;
}) {
  const t = useTranslations("apps.connect");
  const ask = useUi((s) => s.draftRequest);
  const { ref, width } = useElementSize();
  const labels = [t("setUp"), t("askSetUp")] as const;
  // About 7 px a letter, and the icon and the edges of each button.
  const fits = width === 0 || width > (labels[0].length + labels[1].length) * 7.5 + 100;
  const actions = [
    { label: labels[0], icon: IconPlugConnected, variant: main ? "filled" : "default", run: onSetUp },
    {
      label: labels[1],
      icon: IconSparkles,
      variant: "default",
      run: () => ask(t("askSetUpSay", { name, id: appId })),
    },
  ] as const;
  return (
    <div ref={ref} className={main ? "flex w-full flex-wrap gap-2" : "flex shrink-0 gap-2"}>
      {actions.map(({ label, icon: Icon, variant, run }) => {
        const icon = <Icon size={16} aria-hidden="true" />;
        return fits && main ? (
          <Button key={label} size="sm" variant={variant} leftSection={icon} onClick={run}>
            {label}
          </Button>
        ) : (
          <Tooltip key={label} label={label}>
            <Button
              size={main ? "sm" : "compact-sm"}
              variant={variant}
              aria-label={label}
              px={10}
              onClick={run}
            >
              {icon}
            </Button>
          </Tooltip>
        );
      })}
    </div>
  );
}
