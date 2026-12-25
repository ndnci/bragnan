"use client";

import { draftOf, isComplete, replyOf, type ServerAsks, type Written } from "@bragnan/client/question";
import { ApiError } from "@bragnan/sdk";
import { Alert } from "@mantine/core";
import { IconAlertTriangle, IconInfoCircle, IconPlugConnected } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useMcpEvents, useMcpServers, type Automation } from "@/lib/api";
import { useUi } from "@/lib/store";
import { Select } from "../../Select";
import { QuestionInput } from "../../run/ServerQuestion";

const KEY = "event";
const str = (v: unknown) => (typeof v === "string" ? v : null);

/** Why a service did not answer, in the person's words. */
export function useServiceProblem() {
  const t = useTranslations("automations.service");
  const tm = useTranslations("mcp.errors");
  return (code: string, said?: string | null) => {
    const why = t.has(`errors.${code}`) ? t(`errors.${code}`) : tm.has(code) ? tm(code) : tm("refused");
    return said ? `${why} “${said}”` : why;
  };
}

/** The event of a connected service an automation starts from (ADR-0166), while it is chosen. */
export function useServiceEvent(automation: Automation | null, on: boolean) {
  const kept = (automation?.event_kind === "mcp.event" ? automation.event_filter : {}) as Record<
    string,
    unknown
  >;
  const [server, setServer] = useState(str(kept.server_id));
  const [event, setEvent] = useState(str(kept.event));
  const [written, setWritten] = useState<Record<string, Written>>({});
  const [tried, setTried] = useState(false);
  const servers = useMcpServers();
  const events = useMcpEvents(on ? server : null);
  // A program only runs while it is used: it follows nothing.
  const followable = (servers.data?.servers ?? []).filter((s) => s.transport === "http");
  const chosen = events.data?.events.find((e) => e.name === event);
  const same = server === kept.server_id && event === kept.event;
  const given = (same ? (kept.arguments ?? {}) : {}) as Record<string, unknown>;
  const asks: ServerAsks = {
    server: "",
    questions: [
      {
        key: KEY,
        message: "",
        fields: (chosen?.fields ?? []).map((f) => ({ ...f, default: given[f.name] ?? f.default })),
      },
    ],
  };
  const draft = { [KEY]: { ...draftOf(asks)[KEY], ...written } };
  return {
    server,
    event,
    servers,
    events,
    followable,
    chosen,
    fields: asks.questions[0]?.fields ?? [],
    draft: draft[KEY],
    tried,
    /** Shows what is missing. */
    check: () => setTried(true),
    // What was chosen before stays right when the service does not answer now.
    ready: chosen ? !chosen.obstacle && isComplete(asks, draft) : same && server !== null && events.isError,
    filter: {
      server_id: server,
      event,
      arguments: chosen ? (replyOf(asks, draft)[KEY] ?? {}) : given,
    },
    choose: (id: string | null) => {
      setServer(id);
      setEvent(id === kept.server_id ? str(kept.event) : null);
      setWritten({});
      setTried(false);
    },
    pick: (name: string | null) => {
      setEvent(name);
      setWritten({});
      setTried(false);
    },
    write: (name: string, value: Written) => setWritten((w) => ({ ...w, [name]: value })),
  };
}

export function ServiceEvent({
  of: s,
  follows,
}: {
  of: ReturnType<typeof useServiceEvent>;
  follows: Automation["follows"];
}) {
  const t = useTranslations("automations.service");
  const problem = useServiceProblem();
  const openSettings = useUi((ui) => ui.openSettings);
  const name = s.followable.find((x) => x.id === s.server)?.name ?? follows?.service ?? "";
  const failed = s.events.isError
    ? problem(
        s.events.error instanceof ApiError ? (s.events.error.fields[0]?.code ?? "refused") : "unreachable",
      )
    : null;
  return (
    <div className="flex flex-col gap-3" data-testid="service-event">
      <div className="grid gap-3 sm:grid-cols-2">
        <Select
          size="xs"
          label={t("service")}
          placeholder={t("chooseService")}
          data={s.followable.map((x) => ({
            value: x.id,
            label: x.name,
            hint: x.enabled ? undefined : t("off"),
          }))}
          value={s.followable.some((x) => x.id === s.server) ? s.server : null}
          allowDeselect={false}
          error={s.tried && !s.server ? t("required") : undefined}
          actions={[
            {
              label: t("connect"),
              icon: <IconPlugConnected size={16} aria-hidden="true" />,
              run: () => openSettings("mcp"),
            },
          ]}
          onChange={s.choose}
        />
        {s.server && (s.events.data?.tells || s.events.isPending) && (
          <Select
            size="xs"
            label={t("event")}
            placeholder={s.events.isPending ? t("asking", { service: name }) : t("chooseEvent")}
            disabled={s.events.isPending}
            data={(s.events.data?.events ?? []).map((e) => ({
              value: e.name,
              label: e.name,
              hint: e.obstacle ? t(`obstacles.${e.obstacle}`) : e.description || undefined,
              disabled: !!e.obstacle,
            }))}
            value={s.chosen?.name ?? null}
            allowDeselect={false}
            error={s.tried && !s.chosen ? t("required") : undefined}
            onChange={s.pick}
          />
        )}
      </div>
      {s.events.data && !s.events.data.tells && (
        <Alert color="yellow" variant="light" icon={<IconInfoCircle size={18} />}>
          {t("silent", { service: name })}
        </Alert>
      )}
      {failed && (
        <Alert
          color="orange"
          variant="light"
          icon={<IconAlertTriangle size={18} />}
          title={t("notAnswering", { service: name })}
        >
          {failed}
        </Alert>
      )}
      {!failed && follows?.error && (
        <Alert
          color="orange"
          variant="light"
          icon={<IconAlertTriangle size={18} />}
          title={t("notAnswering", { service: follows.service })}
        >
          {problem(follows.error, follows.said)}
        </Alert>
      )}
      {s.fields.length > 0 && (
        <div className="grid gap-3 sm:grid-cols-2">
          {s.fields.map((f) => (
            <QuestionInput
              key={`${s.server}:${s.event}:${f.name}`}
              field={f}
              value={s.draft[f.name] ?? null}
              wrong={s.tried}
              onChange={(v) => s.write(f.name, v)}
            />
          ))}
        </div>
      )}
      <p className="m-0 text-xs text-muted">{t("hint")}</p>
    </div>
  );
}
