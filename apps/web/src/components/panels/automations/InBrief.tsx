"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconAlertTriangle, IconCheck, IconHandStop, IconSunOff, IconSunrise } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { Alert } from "@/components/Alert";
import { useAutomations, useSetAutomationsInBrief, type Automation } from "@/lib/api";
import { Explained, Fact } from "../../Explain";
import { useNotify } from "../ui";

const NONE = { done: 0, stopped: 0, failed: 0 };

/** How the last runs of an automation ended; nothing for one that has not run yet. */
export function RunCounts({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.counts");
  // Absent in what was kept on the device before the server knew how to count.
  const { done, stopped, failed } = (a.counts as Automation["counts"] | undefined) ?? NONE;
  if (done + stopped + failed === 0) return null;
  return (
    <>
      {done > 0 && (
        <Fact icon={IconCheck} info={t("doneInfo")}>
          {t("done", { count: done })}
        </Fact>
      )}
      {stopped > 0 && (
        <Fact icon={IconHandStop} info={t("stoppedInfo")}>
          {t("stopped", { count: stopped })}
        </Fact>
      )}
      {failed > 0 && (
        <Fact icon={IconAlertTriangle} info={t("failedInfo")}>
          {t("failed", { count: failed })}
        </Fact>
      )}
    </>
  );
}

/** Puts one automation in the morning brief, or takes it out (ADR-0250). Nothing for one that cannot be told there. */
export function InBriefButton({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.inBrief");
  const notify = useNotify();
  const set = useSetAutomationsInBrief();
  if (!a.in_brief) return null;
  const told = a.in_brief === "told";
  const Icon = told ? IconSunOff : IconSunrise;
  return (
    <Tooltip label={told ? t("takeOut") : t("put")} multiline w="max-content" maw={280}>
      <ActionIcon
        variant="subtle"
        color="gray"
        aria-label={told ? t("takeOutNamed", { name: a.name }) : t("putNamed", { name: a.name })}
        data-does={told ? t("takeOut") : t("put")}
        loading={set.isPending}
        onClick={() =>
          set.mutate(
            { ids: [a.id], told: !told },
            {
              onSuccess: () => notify.saved(told ? t("takenOut") : t("putDone")),
              onError: notify.error,
            },
          )
        }
      >
        <Icon size={16} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}

/** What comes around the time of the brief and is told alone: Bragnan proposes, the person answers once. */
export function BriefProposal() {
  const t = useTranslations("automations.inBrief");
  const tips = useTranslations("tips");
  const format = useFormatter();
  const notify = useNotify();
  const set = useSetAutomationsInBrief();
  const near = useAutomations().data?.filter((a) => a.in_brief === "proposed") ?? [];
  if (near.length === 0) return null;
  const answer = (told: boolean) =>
    set.mutate(
      { ids: near.map((a) => a.id), told },
      {
        onSuccess: () => notify.saved(told ? t("putDone") : t("keptApart")),
        onError: notify.error,
      },
    );
  return (
    <Alert color="accent" variant="light" title={t("proposeTitle")} data-testid="brief-proposal">
      <div className="flex flex-col gap-3">
        <span className="words">
          {t("propose", { names: format.list(near.map((a) => a.name)), count: near.length })}
        </span>
        <div className="flex flex-wrap gap-2">
          <Explained info={tips("putInBrief")}>
            <Button size="compact-sm" loading={set.isPending} onClick={() => answer(true)}>
              {t("accept")}
            </Button>
          </Explained>
          <Explained info={tips("keepApart")}>
            <Button
              size="compact-sm"
              variant="default"
              disabled={set.isPending}
              onClick={() => answer(false)}
            >
              {t("keepApart")}
            </Button>
          </Explained>
        </div>
      </div>
    </Alert>
  );
}
