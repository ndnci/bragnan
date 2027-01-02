"use client";

import { ActionIcon, Button, Switch, Tooltip } from "@mantine/core";
import { IconCopy, IconMessagePlus, IconPlayerPlay, IconSparkles, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useAutomations,
  useDeleteAutomation,
  useMe,
  useRunAutomation,
  useSetAutomationPaused,
  type Automation,
} from "@/lib/api";
import { usePanelPage } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { useThing } from "@/lib/thing";
import { DisabledReason, InfoBadge } from "../Explain";
import { useWorkspaceLabel } from "../WorkspaceIcon";
import { AskBar, AskWindow } from "./automations/Ask";
import { AutomationCare } from "./automations/Care";
import { AutomationEditor } from "./automations/Editor";
import { RunHistory } from "./automations/History";
import { OnPage } from "./automations/OnPage";
import { BriefProposal, InBriefButton, RunCounts } from "./automations/InBrief";
import { ScriptAutomation } from "./automations/Script";
import { SignIns } from "./automations/SignIns";
import { describeTrigger } from "./automations/describe";
import { useServiceProblem } from "./automations/ServiceEvent";
import { BriefSettings } from "./BriefSettings";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

/**
 * Automations (T-002, ADR-0066). Bragnan sets them up from the chat: "New automation" opens the
 * chat with ideas to fill in. Here the person follows them: pauses, runs now, changes when they
 * run, reads their program and history, and approves a new program. A scheduled request written
 * by hand stays possible, as a secondary option.
 */
export default function AutomationsPanel() {
  const t = useTranslations("automations");
  const list = useAutomations();
  const { automation: selected, ask } = usePanelRoute("automations");
  const go = useUi((s) => s.go);
  const setSelected = (automation?: string) => go({ panel: "automations", automation });
  const openTemplates = useUi((s) => s.openAutomationTemplates);
  const [creating, setCreating] = useState(false);
  /** The one a new one starts from. */
  const [from, setFrom] = useState<Automation | null>(null);
  const duplicate = (a: Automation) => {
    setFrom(a);
    setCreating(true);
    setSelected();
  };
  const made = () => {
    setCreating(false);
    setFrom(null);
  };
  const current = list.data?.find((a) => a.id === selected) ?? null;
  // Reminders are kept in the inbox, under Reminders (ADR-0068).
  const shown = list.data?.filter((a) => a.purpose !== "reminder") ?? [];

  usePanelPage(1, creating ? "new" : (selected ?? "list"));

  if (!list.data) return <PanelSkeleton />;

  const asking = <AskWindow automation={ask ? current : null} onClose={() => setSelected(selected)} />;

  if (current?.purpose === "brief") {
    return (
      <div className="flex flex-col gap-4">
        {asking}
        <AskBar automation={current} />
        <BriefSettings onClose={() => setSelected()} />
        <RunHistory automation={current} />
      </div>
    );
  }

  if (current?.purpose === "page") {
    return (
      <div className="flex flex-col gap-4">
        {asking}
        <OnPage automation={current} onClose={() => setSelected()} />
        <RunHistory automation={current} />
      </div>
    );
  }

  if (current?.action === "script") {
    return (
      <div className="flex flex-col gap-4">
        {asking}
        <AutomationCare automation={current} />
        <ScriptAutomation key={current.id} automation={current} onClose={() => setSelected()} />
        <RunHistory automation={current} />
      </div>
    );
  }

  if (creating || current) {
    const shownNow = creating ? null : current;
    return (
      <div className="flex flex-col gap-4">
        {asking}
        {shownNow && <AutomationCare automation={shownNow} />}
        <AutomationEditor
          key={shownNow ? shownNow.id + shownNow.updated_at : `new${from?.id ?? ""}`}
          automation={shownNow}
          from={from}
          onDone={(id) => {
            made();
            setSelected(id);
          }}
          onClose={() => {
            made();
            setSelected();
          }}
          onDuplicate={duplicate}
        />
        {shownNow && <SignIns automation={shownNow} />}
        {shownNow && <RunHistory automation={shownNow} />}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <BriefProposal />
      <Card
        id="automations-list"
        title={t("title")}
        intro={t("intro")}
        actions={
          <>
            <Tooltip label={t("byHandInfo")} multiline w={260}>
              <Button
                size="compact-sm"
                variant="default"
                leftSection={<IconMessagePlus size={14} aria-hidden="true" />}
                onClick={() => setCreating(true)}
              >
                {t("byHand")}
              </Button>
            </Tooltip>
            <Button
              data-guide="automations.add"
              size="compact-sm"
              leftSection={<IconSparkles size={14} aria-hidden="true" />}
              onClick={openTemplates}
            >
              {t("new")}
            </Button>
          </>
        }
      >
        {shown.length === 0 ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
            {shown.map((a) => (
              <Row
                key={a.id}
                automation={a}
                onOpen={() => setSelected(a.id)}
                onDuplicate={() => duplicate(a)}
                onAsk={() => go({ panel: "automations", automation: a.id, ask: true })}
              />
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}

/** What stops the service an automation follows from starting it. */
function ServiceState({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.service");
  const problem = useServiceProblem();
  const f = a.follows;
  if (!f)
    return (
      <InfoBadge info={t("goneInfo")} size="xs" variant="light" color="red">
        {t("gone")}
      </InfoBadge>
    );
  if (!f.enabled)
    return (
      <InfoBadge info={t("offInfo", { service: f.service })} size="xs" variant="light" color="gray">
        {t("off")}
      </InfoBadge>
    );
  if (!f.error) return null;
  return (
    <InfoBadge
      info={`${problem(f.error, f.said)} ${t("againInfo")}`}
      size="xs"
      variant="light"
      color="orange"
    >
      {t("noAnswer")}
    </InfoBadge>
  );
}

/** The shared space whose members it answers. */
function ForSpace({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.forWhom");
  const label = useWorkspaceLabel();
  const space = useMe().data?.workspaces.find((w) => w.id === a.workspace_id);
  if (!space || (a.action_config as { for_space?: boolean }).for_space !== true) return null;
  return (
    <InfoBadge info={t("spaceAbout")} size="xs" variant="light" color="accent">
      {t("space", { name: label(space) })}
    </InfoBadge>
  );
}

function Row({
  automation: a,
  onOpen,
  onDuplicate,
  onAsk,
}: {
  automation: Automation;
  onOpen: () => void;
  onDuplicate: () => void;
  onAsk: () => void;
}) {
  const t = useTranslations("automations");
  const format = useFormatter();
  const notify = useNotify();
  const paused = useSetAutomationPaused();
  const run = useRunAutomation();
  const remove = useDeleteAutomation();
  const active = a.status === "active";
  const runReason = !active
    ? t("runPaused")
    : a.action === "script" && a.script_version == null
      ? t("script.runNotApproved")
      : null;
  const tr = useTranslations("rightClick");
  const tips = useTranslations("tips");
  const thing = useThing(() => [
    {
      id: "duplicate",
      label: tr("duplicate"),
      hint: tips("automationDuplicate"),
      sign: <IconCopy size={16} stroke={1.7} />,
      // The brief is one for each person, a text belongs to its page, and a program is approved for its own automation.
      off:
        a.purpose === "brief"
          ? tr("notBrief")
          : a.purpose === "page"
            ? tr("notPage")
            : a.action === "script"
              ? tr("notScript")
              : undefined,
      run: onDuplicate,
    },
  ]);
  return (
    <li
      ref={thing}
      className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
    >
      <Switch
        size="sm"
        color="accent"
        checked={active}
        disabled={paused.isPending}
        aria-label={active ? t("pause", { name: a.name }) : t("resume", { name: a.name })}
        onChange={() => paused.mutate({ id: a.id, paused: active }, { onError: notify.error })}
      />
      <button type="button" className="words cursor-pointer text-start" onClick={onOpen}>
        <span className="block text-sm">{a.name}</span>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          <span>{describeTrigger(a, t)}</span>
          <span aria-hidden="true">·</span>
          <span>{t(`actions.${a.action}`)}</span>
          <ForSpace automation={a} />
          {a.purpose === "alert" && (
            <InfoBadge info={t("alertInfo")} size="xs" variant="light" color="accent">
              {t("alert")}
            </InfoBadge>
          )}
          {a.action === "script" && (a.script_pending || a.script_version == null) && (
            <InfoBadge info={t("approvalInfo")} size="xs" variant="light" color="yellow">
              {t("approval")}
            </InfoBadge>
          )}
          {a.proposal && (
            <InfoBadge info={t("proposal.info")} size="xs" variant="light" color="yellow">
              {t("proposal.badge")}
            </InfoBadge>
          )}
          {a.in_brief === "told" && (
            <InfoBadge info={t("inBrief.badgeInfo")} size="xs" variant="light" color="accent">
              {t("inBrief.badge")}
            </InfoBadge>
          )}
          {a.created_by_agent && (
            <InfoBadge info={t("byAgentInfo")} size="xs" variant="light" color="accent">
              {t("byAgent")}
            </InfoBadge>
          )}
          {a.event_kind === "mcp.event" && <ServiceState automation={a} />}
          {!active && (
            <InfoBadge
              info={a.gave_up ? t("trouble.pausedAbout") : t("pausedInfo")}
              size="xs"
              variant="light"
              color={a.gave_up ? "orange" : "gray"}
            >
              {a.gave_up ? t("trouble.badge") : t("paused")}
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
          <RunCounts automation={a} />
        </span>
      </button>
      <div className="flex items-center gap-1">
        <InBriefButton automation={a} />
        <Tooltip label={t("ask.button")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("ask.named", { name: a.name })}
            data-does={t("ask.button")}
            onClick={onAsk}
          >
            <IconSparkles size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
        <DisabledReason reason={runReason}>
          <Tooltip label={t("runNow")} disabled={runReason !== null}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("runNowNamed", { name: a.name })}
              data-does={t("runNow")}
              disabled={runReason !== null}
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
            data-does={t("delete")}
            loading={remove.isPending}
            onClick={async () => {
              if (
                await confirmAction({
                  message: t("deleteConfirm", { name: a.name }),
                  confirmLabel: t("delete"),
                })
              ) {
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
