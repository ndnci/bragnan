"use client";

import { Button } from "@mantine/core";
import { IconArrowNarrowRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useAnswerAutomationProposal, type Automation } from "@/lib/api";
import { InfoBadge } from "../../Explain";
import { useNotify } from "../ui";
import { AskBar } from "./Ask";
import { describeTrigger } from "./describe";

type Proposal = NonNullable<Automation["proposal"]>;

/** One part that changes: as it is, then as it would be. */
function Part({ name, before, after }: { name: string; before: string; after: string }) {
  const t = useTranslations("automations.proposal");
  const long = before.length + after.length > 90;
  return (
    <div className="flex flex-col gap-1">
      <dt className="text-xs text-muted">{name}</dt>
      <dd
        className={
          long ? "m-0 grid gap-2 text-sm sm:grid-cols-2" : "m-0 flex flex-wrap items-center gap-2 text-sm"
        }
      >
        <span
          className={
            long ? "words whitespace-pre-wrap rounded-lg bg-surface p-2 text-muted" : "words text-muted"
          }
        >
          <span className="sr-only">{t("now")} </span>
          {before}
        </span>
        <span
          className={
            long
              ? "words whitespace-pre-wrap rounded-lg border border-accent/40 p-2"
              : "words flex items-center gap-2 font-medium"
          }
        >
          {!long && (
            <IconArrowNarrowRight
              size={16}
              aria-hidden="true"
              className="shrink-0 text-muted rtl:-scale-x-100"
            />
          )}
          <span className="min-w-0 break-words">
            <span className="sr-only">{t("proposed")} </span>
            {after}
          </span>
        </span>
      </dd>
    </div>
  );
}

function Parts({ automation: a, proposal: p }: { automation: Automation; proposal: Proposal }) {
  const t = useTranslations("automations.proposal");
  const ta = useTranslations("automations");
  const { before, after } = p;
  const when = (c: Proposal["before"]) =>
    describeTrigger({ ...a, schedule: c.schedule, schedule_kind: c.schedule_kind ?? a.schedule_kind }, ta);
  const told = (only: boolean | null | undefined) => (only ? t("onlyNew") : t("everyTime"));
  return (
    <dl className="m-0 flex flex-col gap-3">
      {after.only_new != null && (
        <Part name={t("tells")} before={told(before.only_new)} after={told(after.only_new)} />
      )}
      {after.schedule != null && <Part name={ta("fields.when")} before={when(before)} after={when(after)} />}
      {after.prompt != null && (
        <Part name={ta("fields.prompt")} before={before.prompt ?? ""} after={after.prompt} />
      )}
      {after.inbox != null && <Part name={ta("fields.list")} before={t("listGone")} after={t("inbox")} />}
    </dl>
  );
}

/** A change Bragnan proposes for an automation (ADR-0194): why, what it changes, Accept or Decline. */
function ProposalCard({ automation: a, proposal: p }: { automation: Automation; proposal: Proposal }) {
  const t = useTranslations("automations.proposal");
  const notify = useNotify();
  const decide = useAnswerAutomationProposal();
  const answer = (accept: boolean) =>
    decide.mutate(
      { id: a.id, proposalId: p.id, accept },
      {
        onSuccess: () => notify.saved(accept ? t("accepted") : t("declined")),
        onError: notify.error,
      },
    );
  return (
    <section
      className="flex shrink-0 flex-col gap-3 rounded-2xl border border-accent/40 bg-bg p-4"
      aria-labelledby={`proposal-${p.id}`}
      data-testid="automation-proposal"
      data-decide=""
    >
      <div className="flex flex-wrap items-center gap-2">
        <h3 id={`proposal-${p.id}`} className="m-0 flex-1 text-sm font-medium">
          {t("title", { name: a.name })}
        </h3>
        <InfoBadge info={t("info")} size="xs" variant="light" color="yellow">
          {t("waiting")}
        </InfoBadge>
      </div>
      <p className="m-0 text-sm">{p.why === "list_gone" ? t("whyListGone") : p.reason}</p>
      <Parts automation={a} proposal={p} />
      <div className="flex flex-wrap gap-2">
        <Button size="compact-sm" loading={decide.isPending} onClick={() => answer(true)}>
          {t("accept")}
        </Button>
        <Button size="compact-sm" variant="default" disabled={decide.isPending} onClick={() => answer(false)}>
          {t("decline")}
        </Button>
      </div>
    </section>
  );
}

/** Above its settings: ask for something, what went wrong, and the change that waits for its person. */
export function AutomationCare({ automation }: { automation: Automation }) {
  return (
    <>
      <AskBar automation={automation} />
      {automation.proposal && <ProposalCard automation={automation} proposal={automation.proposal} />}
    </>
  );
}
