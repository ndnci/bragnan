"use client";

import { Accordion, Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconArrowBackUp, IconSettings } from "@tabler/icons-react";
import { useNow, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import {
  useDecideSkillChange,
  useRestoreSkillVersion,
  useSkillLearning,
  useSkills,
  useSkillVersions,
  useTools,
  type Skill,
} from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useToolTitle } from "@/lib/tools";
import { DiffText } from "../../DiffText";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { SkillList } from "./SkillList";
import { Explained } from "../../Explain";

const WEEK = 7 * 24 * 3600 * 1000;

/** Waiting for the person: a skill to read, or a change to one they have. */
export const toDecide = (s: Skill) => s.status === "review" || !!s.proposal;

/** What Bragnan learned (ADR-0095): what waits for a decision, what is new this week, the rest. */
export function LearnedSkills({ views, onOpen }: { views: ReactNode; onOpen: (id: string) => void }) {
  const t = useTranslations("skills.learning");
  const list = useSkills();
  const learning = useSkillLearning();
  const openSettings = useUi((s) => s.openSettings);
  const now = useNow({ updateInterval: 60_000 });
  if (!list.data || !learning.data) return <PanelSkeleton rows={3} />;

  const mine = list.data
    .filter((s) => s.source === "agent" || s.changed_by === "agent" || s.proposal)
    .sort((a, b) => b.changed_at.localeCompare(a.changed_at));
  const decide = mine.filter(toDecide);
  const rest = mine.filter((s) => !toDecide(s));
  const recent = rest.filter(
    (s) => s.changed_by === "agent" && Date.parse(s.changed_at) > now.getTime() - WEEK,
  );
  const earlier = rest.filter((s) => !recent.includes(s));
  const groups = [
    { id: "decide", skills: decide },
    { id: "week", skills: recent },
    { id: "earlier", skills: earlier },
  ] as const;
  return (
    <div className="flex flex-col gap-4">
      {views}
      <Card
        id="skills-learning"
        title={t("title")}
        intro={t("intro")}
        actions={
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconSettings size={14} aria-hidden="true" />}
            onClick={() => openSettings("agent")}
          >
            {t("change")}
          </Button>
        }
      >
        <p className="m-0 text-sm">
          {t(`mode.${learning.data.mode as "off" | "propose" | "apply" | "all"}`)}
        </p>
        {mine.length === 0 && <Empty>{t("empty")}</Empty>}
      </Card>
      {groups.map(
        ({ id, skills }) =>
          skills.length > 0 && (
            <Card key={id} id={`skills-${id}`} title={t(`${id}Title`)} intro={t(`${id}Intro`)}>
              <SkillList skills={skills} label={t(`${id}Title`)} onOpen={onOpen} learned />
            </Card>
          ),
      )}
    </div>
  );
}

type Written = Pick<Skill, "description" | "instructions" | "tools">;

/** The whole text of a skill, so that a comparison shows everything that changes. */
function useWritten(): (s: Written) => string {
  const t = useTranslations("skills.fields");
  const title = useToolTitle();
  const known = useTools();
  return (s) => {
    const names = s.tools.map((n) => title(n, known.data?.tools.find((x) => x.name === n)?.title ?? n));
    const tools = names.length ? `\n\n${t("tools")}: ${names.join(", ")}` : "";
    return `${t("description")}: ${s.description}${tools}\n\n${s.instructions}`;
  };
}

/** A change Bragnan proposes: what would change, why, and the person's answer. */
export function SkillProposal({ skill }: { skill: Skill }) {
  const tips = useTranslations("tips");
  const t = useTranslations("skills.learning");
  const notify = useNotify();
  const written = useWritten();
  const decide = useDecideSkillChange();
  const change = skill.proposal;
  if (!change) return null;
  const kind = change.kind;
  const answer = (accept: boolean) =>
    decide.mutate(
      { id: change.id, accept },
      { onSuccess: () => notify.saved(t(accept ? "accepted" : "refused")), onError: notify.error },
    );
  const busy = (accept: boolean) => decide.isPending && decide.variables.accept === accept;
  return (
    <Alert color="yellow" variant="light" title={t(`proposal.${kind}`)}>
      <div className="flex flex-col gap-3 text-sm">
        <span>{t(`proposal.${kind}Body`, { other: change.replaces ?? "" })}</span>
        {change.reason && <span>{t("why", { reason: change.reason })}</span>}
        {kind !== "retire" && (
          <DiffText
            label={t("diff")}
            before={written(skill)}
            after={written({
              description: change.description ?? skill.description,
              instructions: change.instructions ?? skill.instructions,
              tools: change.tools ?? skill.tools,
            })}
          />
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            size="compact-sm"
            loading={busy(true)}
            disabled={decide.isPending}
            onClick={() => answer(true)}
          >
            {t(`proposal.${kind}Accept`)}
          </Button>
          <Explained info={tips("skill.refuse")}>
            <Button
              size="compact-sm"
              variant="default"
              loading={busy(false)}
              disabled={decide.isPending}
              onClick={() => answer(false)}
            >
              {t("refuse")}
            </Button>
          </Explained>
        </div>
      </div>
    </Alert>
  );
}

/** How often requests followed this skill, and how they ended. */
export function SkillUse({ skill }: { skill: Skill }) {
  const t = useTranslations("skills.learning");
  const ago = useRelativeTime();
  const { count, worked, failed, last_at } = skill.uses;
  return (
    <Card id="skill-uses" title={t("usesTitle")} intro={t("usesIntro")}>
      {count === 0 ? (
        <Empty>{t("notUsed")}</Empty>
      ) : (
        <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted">{t("followed")}</dt>
          <dd className="m-0">{t("times", { count })}</dd>
          <dt className="text-muted">{t("worked")}</dt>
          <dd className="m-0">{t("times", { count: worked })}</dd>
          <dt className="text-muted">{t("failed")}</dt>
          <dd className="m-0">{t("times", { count: failed })}</dd>
          {last_at && (
            <>
              <dt className="text-muted">{t("last")}</dt>
              <dd className="m-0">{ago(last_at)}</dd>
            </>
          )}
        </dl>
      )}
    </Card>
  );
}

/** Every text a skill had: who wrote it, why, what changed, and the way back. */
export function SkillHistory({ skill }: { skill: Skill }) {
  const t = useTranslations("skills.learning");
  const versions = useSkillVersions(skill.id);
  const restore = useRestoreSkillVersion();
  const notify = useNotify();
  const written = useWritten();
  const ago = useRelativeTime();
  if (!versions.data) return <PanelSkeleton rows={2} />;
  if (versions.data.length === 0) return null;
  const all = [{ ...skill, reason: skill.change_reason }, ...versions.data];
  const putBack = async (version: number) => {
    if (
      !(await confirmAction({
        message: t("putBackConfirm", { version }),
        confirmLabel: t("putBack"),
        danger: false,
      }))
    )
      return;
    restore.mutate(
      { id: skill.id, version },
      { onSuccess: () => notify.saved(t("isBack", { version })), onError: notify.error },
    );
  };
  return (
    <Card id="skill-history" title={t("historyTitle")} intro={t("historyIntro")}>
      <Accordion variant="separated" multiple>
        {all.map((v, i) => {
          const before = all[i + 1];
          return (
            <Accordion.Item key={v.version} value={String(v.version)}>
              <Accordion.Control>
                <span className="block text-sm">
                  {t(i === 0 ? "revisionNow" : "revision", { version: v.version })}
                </span>
                <span className="block text-xs text-muted">
                  {t(`by.${v.changed_by as "user"}`)} · {ago(v.changed_at)}
                </span>
              </Accordion.Control>
              <Accordion.Panel>
                <div className="flex flex-col items-start gap-3 text-sm">
                  {v.restored_from != null && <span>{t("restored", { version: v.restored_from })}</span>}
                  {v.reason && <span>{t("why", { reason: v.reason })}</span>}
                  <div className="w-full">
                    <DiffText
                      label={t("diff")}
                      // The first one that was kept has nothing to be compared with: it shows as it is.
                      before={written(before ?? v)}
                      after={written(v)}
                    />
                  </div>
                  {i > 0 && (
                    <Button
                      size="compact-sm"
                      variant="default"
                      leftSection={<IconArrowBackUp size={14} aria-hidden="true" />}
                      loading={restore.isPending && restore.variables.version === v.version}
                      onClick={() => putBack(v.version)}
                    >
                      {t("putBack")}
                    </Button>
                  )}
                </div>
              </Accordion.Panel>
            </Accordion.Item>
          );
        })}
      </Accordion>
    </Card>
  );
}
