"use client";

import { Button } from "@mantine/core";
import { IconBellOff, IconShieldCheck } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useAnswerProposal, useHabits, type HabitProposal } from "@/lib/api";
import { useToolTitle } from "@/lib/tools";
import { LimitProposal } from "./LimitProposal";
import { useNotify } from "./panels/ui";
import { Explained } from "./Explain";

/**
 * What the person does each time and could decide once (ADR-0134): a tool they always approve, messages they
 * never open, a limit that keeps stopping their requests. Bragnan only proposes; "no" is for good, and nothing shows when there is nothing to say.
 */
export function HabitProposals({ enabled = true }: { enabled?: boolean }) {
  const t = useTranslations("corrections.proposals");
  const { data } = useHabits(enabled);
  if (!data?.proposals.length) return null;
  return (
    <section
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3"
      aria-label={t("title")}
      data-testid="habit-proposals"
    >
      <h3 className="m-0 text-sm font-semibold">{t("title")}</h3>
      {data.proposals.map((p) =>
        p.limit ? (
          <LimitProposal key={`${p.kind}:${p.key}`} proposal={p} />
        ) : (
          <Proposal key={`${p.kind}:${p.key}`} proposal={p} />
        ),
      )}
    </section>
  );
}

function Proposal({ proposal: p }: { proposal: HabitProposal }) {
  const tips = useTranslations("tips");
  const t = useTranslations("corrections.proposals");
  const kinds = useTranslations("inbox.kinds");
  const tabs = useTranslations("settings.tabs");
  const toolTitle = useToolTitle();
  const answer = useAnswerProposal();
  const notify = useNotify();
  const tool = p.kind === "approval";
  const kind = p.key as Parameters<typeof kinds>[0];
  const name = tool ? toolTitle(p.key, p.title ?? p.key) : kinds.has(kind) ? kinds(kind) : p.key;
  const say = (accept: boolean) =>
    answer.mutate(
      { kind: p.kind, key: p.key, accept },
      {
        onError: notify.error,
        onSuccess: () => {
          if (accept)
            notify.saved(
              tool
                ? t("allowed", { place: tabs("permissions") })
                : t("stopped", { place: tabs("notifications") }),
            );
        },
      },
    );
  const Icon = tool ? IconShieldCheck : IconBellOff;
  const chosen = answer.variables?.accept;
  return (
    <div className="flex items-start gap-3">
      <Icon size={18} className="mt-0.5 shrink-0 text-[var(--accent)]" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="m-0 text-sm [overflow-wrap:anywhere]">
          {t(tool ? "approval" : "notification", { name, count: p.times })}
        </p>
        <div className="mt-2 flex flex-wrap gap-2">
          <Explained info={tips(tool ? "habit.allow" : "habit.stop")}>
            <Button size="compact-sm" loading={answer.isPending && chosen === true} onClick={() => say(true)}>
              {t(tool ? "allow" : "stop")}
            </Button>
          </Explained>
          <Explained info={tips(tool ? "habit.ask" : "habit.send")}>
            <Button
              size="compact-sm"
              variant="default"
              loading={answer.isPending && chosen === false}
              onClick={() => say(false)}
            >
              {t(tool ? "ask" : "send")}
            </Button>
          </Explained>
        </div>
      </div>
    </div>
  );
}
