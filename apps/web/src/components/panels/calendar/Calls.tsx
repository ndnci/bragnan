"use client";

import { Button, TextInput } from "@mantine/core";
import { IconBrandTeams, IconBrandZoom, IconSparkles, IconVideo } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useCan } from "@/lib/access";
import {
  useAttendedCalls,
  useForgetCall,
  useKeepCall,
  useLeaveCall,
  type AttendedCall as Call,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DisabledReason, InfoBadge, Explained } from "../../Explain";
import { Notice } from "../../Notice";
import { OpenOption } from "../OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";

const SERVICES: Record<string, { name: string; Icon: typeof IconVideo }> = {
  meet: { name: "Google Meet", Icon: IconVideo },
  zoom: { name: "Zoom", Icon: IconBrandZoom },
  teams: { name: "Microsoft Teams", Icon: IconBrandTeams },
  jitsi: { name: "Jitsi Meet", Icon: IconVideo },
};

/** Why a call ended, when it has words of its own (`crates/agent/src/meetings.rs`). */
const WHY = [
  "quiet",
  "too_long",
  "not_let_in",
  "refused",
  "account",
  "password",
  "no_such_call",
  "not_started",
  "full",
  "unreachable",
  "budget",
  "engine",
  "deaf",
  "no_browser",
  "lost",
] as const;

const COLORS = {
  coming: "accent",
  waiting: "yellow",
  in: "green",
  leaving: "gray",
  over: "gray",
  missed: "red",
} as const;

function stateOf(c: Call): keyof typeof COLORS {
  if (c.state === "over") return c.began_at ? "over" : "missed";
  if (c.leaving) return "leaving";
  return c.state === "in" || c.state === "waiting" ? c.state : "coming";
}

/** Calendar → Calls (ADR-0222): the video calls Bragnan joins to make the notes. */
export function Calls() {
  const tips = useTranslations("tips");
  const t = useTranslations("calls");
  const tc = useTranslations();
  const { data, error } = useAttendedCalls();
  const draftRequest = useUi((s) => s.draftRequest);
  const allowed = useCan("connect");
  const [link, setLink] = useState("");
  const off = data ? !data.on : false;
  const why = off ? t("offShort") : !allowed ? t("role") : link.trim() ? null : t("needLink");
  return (
    <Card id="calls" title={t("title")} intro={t("intro")}>
      {off ? (
        <Notice tone="warn">
          <div className="flex flex-col items-start gap-2">
            {t("off")}
            <OpenOption section="features" />
          </div>
        </Notice>
      ) : (
        <>
          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (!why) draftRequest(t("asked", { link: link.trim() }));
            }}
          >
            <TextInput
              className="min-w-[14rem] flex-1"
              type="url"
              label={t("link")}
              description={t("linkAbout")}
              placeholder="https://"
              value={link}
              onChange={(e) => setLink(e.currentTarget.value)}
            />
            <DisabledReason info={tips("call.ask")} reason={why}>
              <Button
                type="submit"
                disabled={!!why}
                leftSection={<IconSparkles size={14} aria-hidden="true" />}
              >
                {t("ask")}
              </Button>
            </DisabledReason>
          </form>
          <Notice tone="warn">{t("agree")}</Notice>
        </>
      )}
      {error ? (
        <Notice>{errorMessage(error, tc)}</Notice>
      ) : !data ? (
        <ListSkeleton />
      ) : !data.calls.length ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
          {data.calls.map((c) => (
            <CallRow key={c.id} call={c} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function CallRow({ call: c }: { call: Call }) {
  const tips = useTranslations("tips");
  const t = useTranslations("calls");
  const format = useFormatter();
  const go = useUi((s) => s.go);
  const openFile = useUi((s) => s.openFile);
  const sure = useSure();
  const notify = useNotify();
  const leave = useLeaveCall();
  const keep = useKeepCall();
  const forget = useForgetCall();
  const failed = { onError: notify.error };
  const state = stateOf(c);
  const { name, Icon } = SERVICES[c.service] ?? { name: c.host, Icon: IconVideo };
  const why = WHY.find((w) => w === c.why);
  const when = format.dateTime(new Date(c.began_at ?? c.created_at), {
    dateStyle: "medium",
    timeStyle: "short",
  });
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line px-3 py-3" data-testid="attended-call">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="m-0 break-words text-sm font-medium">{c.title}</p>
          <p className="m-0 mt-0.5 flex flex-wrap items-center gap-x-2 text-xs text-muted">
            <span className="inline-flex items-center gap-1">
              <Icon size={13} aria-hidden="true" />
              {c.service === "jitsi" ? c.host : name}
            </span>
            <span>
              {c.began_at ? t("lasted", { when, minutes: Math.max(1, Math.round(c.seconds / 60)) }) : when}
            </span>
          </p>
        </div>
        <InfoBadge
          className="shrink-0"
          info={t(`about.${state}`)}
          size="xs"
          variant="light"
          color={COLORS[state]}
        >
          {t(`states.${state}`)}
        </InfoBadge>
      </div>
      {why && (
        <Notice tone="warn">
          {t(`why.${why}`)}
          {c.says && ["refused", "unreachable", "account", "no_such_call", "no_browser"].includes(why) && (
            <span className="mt-1 block text-xs">{t("says", { words: c.says })}</span>
          )}
        </Notice>
      )}
      {c.unkept && <Notice tone="warn">{t("unkept")}</Notice>}
      <div className="flex flex-wrap justify-end gap-2">
        {c.state !== "over" && !c.leaving && (
          <Button
            size="xs"
            variant="default"
            loading={leave.isPending}
            onClick={() => sure("leaveCall", { name: c.title }, () => leave.mutate(c.id, failed))}
          >
            {t("leave")}
          </Button>
        )}
        {c.unkept && (
          <Explained info={tips("call.keep")}>
            <Button size="xs" loading={keep.isPending} onClick={() => keep.mutate(c.id, failed)}>
              {t("keep")}
            </Button>
          </Explained>
        )}
        {c.file_id && (
          <Explained info={tips("call.words")}>
            <Button size="xs" variant="default" onClick={() => openFile(c.file_id!)}>
              {t("words")}
            </Button>
          </Explained>
        )}
        {(c.notes_run_id ?? c.run_id) && (
          <Explained info={tips(c.notes_run_id ? "call.notes" : "call.request")}>
            <Button
              size="xs"
              variant={c.notes_run_id ? "filled" : "default"}
              onClick={() => go({ panel: null, request: (c.notes_run_id ?? c.run_id)! })}
            >
              {t(c.notes_run_id ? "notes" : "request")}
            </Button>
          </Explained>
        )}
        {c.state === "over" && (
          <Button
            size="xs"
            variant="subtle"
            color="red"
            loading={forget.isPending}
            onClick={() => sure("attendedCall", { name: c.title }, () => forget.mutate(c.id, failed))}
          >
            {t("remove")}
          </Button>
        )}
      </div>
    </li>
  );
}
