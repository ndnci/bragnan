"use client";

import {
  EVERY_CHOICES,
  inUnits,
  KEEP_CHOICES,
  liveProblem,
  withOwn,
  type Followed,
} from "@bragnan/client/live";
import { viewOf, type ViewName } from "@bragnan/client/views";
import { ActionIcon, Alert, Button, Popover, Tooltip, useDirection } from "@mantine/core";
import { useIntersection } from "@mantine/hooks";
import { IconAlertTriangle, IconPlugConnected, IconRefresh, IconSettings } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMemo, useState, type ReactNode } from "react";
import { useLiveView } from "@/lib/live";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { useAnswer, WrittenAs } from "./context";
import { Repair } from "./useSend";
import { Shown, Waiting } from "./views";
import { Frame, FrameActions } from "./views/parts";

/**
 * A view whose data comes from an API the person connected (ADR-0138): the server reads it, and this
 * says where it comes from, how old it is, and lets the person choose how it is kept up to date.
 */
export function LiveView({
  name,
  body,
  title,
  api: slug,
  instead,
}: {
  name: ViewName;
  body: string;
  title?: string;
  api: string;
  instead: ReactNode;
}) {
  const t = useTranslations("views.live");
  const { id, written } = useAnswer();
  const notify = useNotify();
  // An answer reads in the direction of its own language; what Bragnan says in it, in that of the app.
  const { dir } = useDirection();
  const { ref, entry } = useIntersection();
  const seen = entry?.isIntersecting ?? false;
  const { query, again, settle } = useLiveView(id, { name, body }, seen, !!id && written);
  const now = query.data;
  const data = now?.data;
  const view = useMemo(() => (data ? viewOf(name, data) : null), [name, data]);
  const readAt = now?.read_at ?? null;
  const here = useMemo(() => ({ name, body, readAt }), [name, body, readAt]);

  // Not an answer of this person, or not one any more: what was written says at least what it was.
  if (!id || query.isError) return instead;
  if (!now || (now.state === "reading" && !view)) return <Waiting />;

  const api = now.api?.name ?? slug;
  const problem = liveProblem(now.problem) ?? (now.data && !view ? "misfit" : null);
  const refresh = (approve = false) => again.mutate(approve, { onError: notify.error });
  const actions =
    now.state === "ask" ? null : (
      <>
        <Tooltip label={t("refresh")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("refresh")}
            loading={again.isPending}
            onClick={() => refresh()}
          >
            <IconRefresh size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
        <Times now={now} api={api} onChange={(times) => settle.mutate(times, { onError: notify.error })} />
      </>
    );
  const fix = problem && <Repair problem={problem} say={t("fixSay", { title: title ?? now.asks, api })} />;
  return (
    <div ref={ref} className="view-live" data-state={now.state}>
      {view ? (
        <WrittenAs.Provider value={here}>
          <FrameActions.Provider value={actions}>
            <Shown name={view.name} data={view.data} instead={instead} />
          </FrameActions.Provider>
        </WrittenAs.Provider>
      ) : (
        <Frame title={title} actions={actions}>
          {now.state === "ask" ? (
            <div className="flex flex-col items-start gap-3" dir={dir}>
              <p className="m-0 text-sm [overflow-wrap:anywhere]">{t("ask", { asks: now.asks, api })}</p>
              <Button size="sm" loading={again.isPending} onClick={() => refresh(true)}>
                {t("allow")}
              </Button>
            </div>
          ) : problem ? (
            <Problem fix={fix}>{t(`problems.${problem}`, { api })}</Problem>
          ) : (
            <p className="m-0 text-sm text-muted" dir={dir}>
              {t("empty", { api })}
            </p>
          )}
        </Frame>
      )}
      {now.state !== "ask" && now.read_at && (
        <div className="view-live-foot" dir={dir}>
          <From api={api} at={now.read_at} />
        </div>
      )}
      {view && problem && now.read_at && (
        <Problem fix={fix}>
          {t(`problems.${problem}`, { api })} {t("stale")}
        </Problem>
      )}
    </div>
  );
}

/** Why it could not be read, and what repairs it. */
function Problem({ fix, children }: { fix: ReactNode; children: ReactNode }) {
  const { dir } = useDirection();
  return (
    <Alert
      dir={dir}
      color="yellow"
      variant="light"
      role="status"
      p="xs"
      className="w-full"
      icon={<IconAlertTriangle size={16} aria-hidden="true" />}
    >
      <div className="flex flex-col items-start gap-2 [overflow-wrap:anywhere]">
        {children}
        {fix}
      </div>
    </Alert>
  );
}

function From({ api, at }: { api: string; at: string }) {
  const ago = useRelativeTime();
  return (
    <span className="inline-flex min-w-0 items-center gap-1">
      <IconPlugConnected size={13} aria-hidden="true" className="shrink-0" />
      <span className="[overflow-wrap:anywhere]">
        {api} · <time dateTime={at}>{ago(at)}</time>
      </span>
    </span>
  );
}

/** How long what was read is kept, and how often it is read again: as the assistant set it, until changed. */
function Times({
  now,
  api,
  onChange,
}: {
  now: Followed;
  api: string;
  onChange: (times: { keep: number; every: number }) => void;
}) {
  const t = useTranslations("views.live");
  const openSettings = useUi((s) => s.openSettings);
  const [open, setOpen] = useState(false);
  const options = (choices: readonly number[], own: number, none: string) =>
    withOwn(choices, own).map((seconds) => {
      const { unit, n } = inUnits(seconds);
      return { value: String(seconds), label: seconds ? t(unit, { n }) : none };
    });
  // Its lists open inside of it: a press on an option is not a press outside.
  const inside = { withinPortal: false } as const;
  return (
    <Popover opened={open} onChange={setOpen} position="bottom-end" width={300} withArrow trapFocus>
      <Popover.Target>
        <Tooltip label={t("settings")} disabled={open}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("settings")}
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            <IconSettings size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </Popover.Target>
      <Popover.Dropdown aria-label={t("settings")}>
        <div className="flex flex-col gap-3 text-start">
          <div className="flex flex-col gap-1 text-sm">
            <strong className="[overflow-wrap:anywhere]">{api}</strong>
            <code className="self-start text-xs [overflow-wrap:anywhere]" dir="ltr">
              {now.asks}
            </code>
            <span className="text-xs text-muted">{t("readsOnly")}</span>
          </div>
          <Select
            size="sm"
            label={t("keep")}
            description={t("keepHelp", { api })}
            allowDeselect={false}
            comboboxProps={inside}
            value={String(now.keep)}
            data={options(KEEP_CHOICES, now.keep, t("keepNone"))}
            onChange={(v) => v && onChange({ keep: Number(v), every: now.every })}
          />
          <Select
            size="sm"
            label={t("every")}
            description={t("everyHelp")}
            allowDeselect={false}
            comboboxProps={inside}
            value={String(now.every)}
            data={options(EVERY_CHOICES, now.every, t("everyNone"))}
            onChange={(v) => v && onChange({ keep: now.keep, every: Number(v) })}
          />
          <Button
            size="compact-sm"
            variant="subtle"
            className="self-start"
            onClick={() => {
              setOpen(false);
              openSettings("apis");
            }}
          >
            {t("apis")}
          </Button>
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}
