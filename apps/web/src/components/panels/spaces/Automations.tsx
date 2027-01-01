"use client";

import { Button } from "@mantine/core";
import {
  IconBell,
  IconBellOff,
  IconBolt,
  IconPlayerPause,
  IconPlus,
  IconSunOff,
  IconSunrise,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Alert } from "@/components/Alert";
import { errorMessage } from "@/lib/errors";
import {
  usePauseSpaceAutomation,
  useSpaceAutomationInBrief,
  useSpaceAutomations,
  useTellOfAutomation,
  type SpaceAutomation,
} from "@/lib/spaces";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import type { WorkspaceLook } from "@/lib/workspaces";
import { DisabledReason, Explained, InfoBadge } from "../../Explain";
import { AutomationEditor } from "../automations/Editor";
import { describeTrigger } from "../automations/describe";
import { ListSkeleton, useNotify } from "../ui";

/** The automations that answer everybody in a space: each is changed by whoever made it, and paused by who runs the space. */
export function SpaceAutomations({ space }: { space: WorkspaceLook }) {
  const t = useTranslations("spaces.automations");
  const tc = useTranslations();
  const tips = useTranslations("tips.spaces");
  const found = useSpaceAutomations(space.id);
  const [making, setMaking] = useState(false);
  if (making)
    return (
      <AutomationEditor
        automation={null}
        space={space.id}
        onDone={() => setMaking(false)}
        onClose={() => setMaking(false)}
      />
    );
  const make = space.role !== "viewer" && (
    <Explained info={tips("makeAutomatic")}>
      <Button
        size="xs"
        className="self-start"
        leftSection={<IconPlus size={15} aria-hidden="true" />}
        onClick={() => setMaking(true)}
      >
        {t("make")}
      </Button>
    </Explained>
  );
  if (found.isError && !found.data) return <Alert color="red">{errorMessage(found.error, tc)}</Alert>;
  if (!found.data) return <ListSkeleton rows={3} />;
  if (found.data.length === 0)
    return (
      <div className="flex flex-col items-center gap-3 px-6 py-8 text-center">
        <IconBolt size={36} stroke={1.3} className="text-accent" aria-hidden="true" />
        <h4 className="m-0 text-sm font-semibold">{t("none")}</h4>
        <p className="m-0 max-w-md text-sm text-muted">{t("about")}</p>
        {make && <div>{make}</div>}
      </div>
    );
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 max-w-xl text-xs text-muted">{t("about")}</p>
      {make}
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("list")}>
        {found.data.map((a) => (
          <Line key={a.id} automation={a} space={space} />
        ))}
      </ul>
    </div>
  );
}

function Line({ automation: a, space }: { automation: SpaceAutomation; space: WorkspaceLook }) {
  const t = useTranslations("spaces.automations");
  const ta = useTranslations("automations");
  const tips = useTranslations("tips.spaces");
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const go = useUi((s) => s.go);
  const pause = usePauseSpaceAutomation(space.id);
  const tell = useTellOfAutomation(space.id);
  const active = a.status === "active";
  const runs = space.role === "owner" || space.role === "admin";
  const { thread_id: thread } = a;
  // What it waits for in a service or in words stays with whoever made it.
  const secret = a.event_kind === "mcp.event" || a.event_kind === "words.said";
  return (
    <li
      data-testid="space-automation"
      className="flex flex-col gap-2 rounded-xl border border-line bg-bg px-4 py-3 sm:flex-row sm:items-center"
    >
      <div className="min-w-0 flex-1">
        <div className="flex items-start justify-between gap-2">
          <span className="min-w-0 break-words text-sm font-medium" dir="auto">
            {a.name}
          </span>
          {!active && (
            <InfoBadge info={t("pausedInfo", { name: a.who })} size="xs" variant="light" color="gray">
              {ta("paused")}
            </InfoBadge>
          )}
        </div>
        <span className="block text-xs text-muted">
          {[
            secret ? t("onEvent") : describeTrigger({ ...a, event_filter: {}, follows: null }, ta),
            a.mine ? t("yours") : t("of", { name: a.who }),
            active &&
              a.next_run_at &&
              ta("nextRun", {
                when: format.dateTime(new Date(a.next_run_at), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: a.timezone,
                }),
              }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
      <div className="flex flex-wrap items-center gap-1">
        <Explained info={tips("toldAutomatic")}>
          <Button
            size="compact-xs"
            variant={a.told ? "light" : "subtle"}
            color={a.told ? undefined : "gray"}
            aria-pressed={a.told}
            leftSection={
              a.told ? (
                <IconBell size={13} aria-hidden="true" />
              ) : (
                <IconBellOff size={13} aria-hidden="true" />
              )
            }
            loading={tell.isPending}
            onClick={() => tell.mutate({ id: a.id, told: !a.told }, { onError: notify.error })}
          >
            {t(a.told ? "told" : "notTold")}
          </Button>
        </Explained>
        <InMyBrief automation={a} space={space.id} />
        {thread && (
          <Explained info={tips("answers")}>
            <Button size="compact-xs" variant="light" onClick={() => go({ panel: "spaces", thread })}>
              {t("answers")}
            </Button>
          </Explained>
        )}
        {a.mine ? (
          <Button
            size="compact-xs"
            variant="subtle"
            onClick={() => go({ panel: "automations", automation: a.id })}
          >
            {t("change")}
          </Button>
        ) : (
          runs &&
          active && (
            <Explained info={tips("pause", { name: a.who })}>
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                leftSection={<IconPlayerPause size={13} aria-hidden="true" />}
                loading={pause.isPending}
                onClick={() =>
                  void sure("spaceAutomation", { name: a.name, who: a.who }, () =>
                    pause.mutate(a.id, { onError: notify.error }),
                  )
                }
              >
                {t("pause")}
              </Button>
            </Explained>
          )
        )}
      </div>
    </li>
  );
}

/** Told in this person's morning brief, or alone. Nothing without a brief, nor for one that a brief cannot tell. */
function InMyBrief({ automation: a, space }: { automation: SpaceAutomation; space: string }) {
  const t = useTranslations("spaces.automations");
  const tips = useTranslations("tips.spaces");
  const notify = useNotify();
  const set = useSpaceAutomationInBrief(space);
  if (!a.in_brief) return null;
  const told = a.in_brief === "told";
  const Icon = told ? IconSunrise : IconSunOff;
  return (
    <DisabledReason
      info={tips(told ? "inBrief" : "notInBrief")}
      reason={a.in_brief === "after" ? t("afterBrief") : null}
    >
      <Button
        size="compact-xs"
        variant={told ? "light" : "subtle"}
        color={told ? undefined : "gray"}
        aria-pressed={told}
        disabled={a.in_brief === "after"}
        leftSection={<Icon size={13} aria-hidden="true" />}
        loading={set.isPending}
        onClick={() => set.mutate({ id: a.id, told: !told }, { onError: notify.error })}
      >
        {t(told ? "inBrief" : "notInBrief")}
      </Button>
    </DisabledReason>
  );
}
