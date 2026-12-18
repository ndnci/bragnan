"use client";

import { ActionIcon, Button, Switch, Tooltip } from "@mantine/core";
import { IconPlayerPlay, IconPlus, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAutomations,
  useDeleteAutomation,
  useRunAutomation,
  useSetAutomationPaused,
  type Automation,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { DisabledReason, InfoBadge } from "../Explain";
import { AutomationEditor } from "./automations/Editor";
import { RunHistory } from "./automations/History";
import { SignIns } from "./automations/SignIns";
import { describeTrigger } from "./automations/describe";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

/** Automations (T-002): routines on a schedule, once, on an event or a signed webhook. */
export default function AutomationsPanel() {
  const t = useTranslations("automations");
  const list = useAutomations();
  const selected = useUi((s) => s.focusAutomation);
  const setSelected = useUi((s) => s.setFocusAutomation);
  const [creating, setCreating] = useState(false);
  const current = list.data?.find((a) => a.id === selected) ?? null;

  if (!list.data) return <PanelSkeleton />;

  if (creating || current) {
    return (
      <div className="flex flex-col gap-4">
        <AutomationEditor
          key={current ? current.id + current.updated_at : "new"}
          automation={current}
          onDone={(id) => {
            setCreating(false);
            setSelected(id);
          }}
          onClose={() => {
            setCreating(false);
            setSelected(null);
          }}
        />
        {current && <SignIns automation={current} />}
        {current && <RunHistory automation={current} />}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="automations-list"
        title={t("title")}
        intro={t("intro")}
        actions={
          <Button
            data-guide="automations.add"
            size="compact-sm"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setCreating(true)}
          >
            {t("new")}
          </Button>
        }
      >
        {list.data.length === 0 ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
            {list.data.map((a) => (
              <Row key={a.id} automation={a} onOpen={() => setSelected(a.id)} />
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}

function Row({ automation: a, onOpen }: { automation: Automation; onOpen: () => void }) {
  const t = useTranslations("automations");
  const format = useFormatter();
  const notify = useNotify();
  const paused = useSetAutomationPaused();
  const run = useRunAutomation();
  const remove = useDeleteAutomation();
  const active = a.status === "active";
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <Switch
        size="sm"
        color="accent"
        checked={active}
        disabled={paused.isPending}
        aria-label={active ? t("pause", { name: a.name }) : t("resume", { name: a.name })}
        onChange={() => paused.mutate({ id: a.id, paused: active }, { onError: notify.error })}
      />
      <button type="button" className="min-w-0 flex-1 cursor-pointer text-left" onClick={onOpen}>
        <span className="block text-sm">{a.name}</span>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          <span>{describeTrigger(a, t)}</span>
          <span aria-hidden="true">·</span>
          <span>{t(`actions.${a.action}`)}</span>
          {a.created_by_agent && (
            <InfoBadge info={t("byAgentInfo")} size="xs" variant="light" color="accent">
              {t("byAgent")}
            </InfoBadge>
          )}
          {!active && (
            <InfoBadge info={t("pausedInfo")} size="xs" variant="light" color="gray">
              {t("paused")}
            </InfoBadge>
          )}
          {active && a.next_run_at && (
            <span>
              {t("nextRun", {
                when: format.dateTime(new Date(a.next_run_at), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: a.timezone,
                }),
              })}
            </span>
          )}
        </span>
      </button>
      <div className="flex items-center gap-1">
        <DisabledReason reason={active ? null : t("runPaused")}>
          <Tooltip label={t("runNow")} disabled={!active}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("runNowNamed", { name: a.name })}
              disabled={!active}
              loading={run.isPending}
              onClick={() =>
                run.mutate(a.id, { onSuccess: () => notify.saved(t("queued")), onError: notify.error })
              }
            >
              <IconPlayerPlay size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </DisabledReason>
        <Tooltip label={t("delete")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("deleteNamed", { name: a.name })}
            loading={remove.isPending}
            onClick={() => {
              if (window.confirm(t("deleteConfirm", { name: a.name }))) {
                remove.mutate(a.id, { onError: notify.error });
              }
            }}
          >
            <IconTrash size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </div>
    </li>
  );
}
