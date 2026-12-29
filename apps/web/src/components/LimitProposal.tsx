"use client";

import { Button, NumberInput } from "@mantine/core";
import { IconFlag } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useAnswerProposal, type HabitProposal } from "@/lib/api";
import { useNotify } from "./panels/ui";
import { Explained } from "./Explain";

type Field = "turns" | "actions" | "ktokens" | "minutes";

/**
 * A limit of the instance that stopped several of their requests, and better values made from what those used
 * (ADR-0223). Who sets the limits accepts them as they are or types others; anyone else sends them to the
 * administrators. `onRaised`: the request that waits at this limit can go on.
 */
export function LimitProposal({ proposal: p, onRaised }: { proposal: HabitProposal; onRaised?: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("corrections.proposals");
  const tabs = useTranslations("settings.tabs");
  const answer = useAnswerProposal();
  const notify = useNotify();
  const [typed, setTyped] = useState<Record<string, number | string> | null>(null);
  const limit = p.limit;
  const main = limit?.changes[0];
  if (!limit || !main) return null;
  const value = (field: string, then: number) => typed?.[field] ?? then;
  const values = Object.fromEntries(limit.changes.map((c) => [c.field, Number(value(c.field, c.then))]));
  const wrong = limit.changes.some((c) => {
    const n = value(c.field, c.then);
    return n === "" || !Number.isInteger(Number(n)) || Number(n) < c.min || Number(n) > c.max;
  });
  const say = (accept: boolean) =>
    answer.mutate(
      { kind: p.kind, key: p.key, accept, values: accept ? values : undefined },
      {
        onError: notify.error,
        onSuccess: () => {
          if (!accept) return;
          notify.saved(limit.asks ? t("asked") : t("raised", { place: tabs("providers") }));
          if (!limit.asks) onRaised?.();
        },
      },
    );
  const chosen = answer.variables?.accept;
  return (
    <div className="flex items-start gap-3" data-testid="limit-proposal">
      <IconFlag size={18} className="mt-0.5 shrink-0 text-[var(--accent)]" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="m-0 text-sm [overflow-wrap:anywhere]">
          {t("limit", { count: p.times, name: t(`fields.${main.field as Field}`) })}
        </p>
        {typed ? (
          <div className="mt-2 grid max-w-md grid-cols-1 gap-2 sm:grid-cols-2">
            {limit.changes.map((c) => (
              <NumberInput
                key={c.field}
                size="sm"
                label={t(`fields.${c.field as Field}`)}
                min={c.min}
                max={c.max}
                step={5}
                allowDecimal={false}
                value={value(c.field, c.then)}
                onChange={(n) => setTyped({ ...typed, [c.field]: n })}
              />
            ))}
          </div>
        ) : (
          <dl className="m-0 mt-1.5 flex flex-col gap-0.5 text-[13px]">
            {limit.changes.map((c) => (
              <div key={c.field} className="flex flex-wrap gap-x-2">
                <dt className="text-muted">{t(`fields.${c.field as Field}`)}</dt>
                <dd className="m-0 font-medium tabular-nums">{t("change", { now: c.now, then: c.then })}</dd>
              </div>
            ))}
          </dl>
        )}
        <p className="m-0 mt-1.5 text-xs text-muted">{t("limitAbout")}</p>
        <div className="mt-2 flex flex-wrap gap-2">
          <Explained
            info={tips(limit.asks ? "limit.askAdmin" : onRaised ? "limit.raiseGoOn" : "limit.raise")}
          >
            <Button
              size="compact-sm"
              loading={answer.isPending && chosen === true}
              disabled={wrong || answer.isPending}
              data-reason-shown
              onClick={() => say(true)}
            >
              {t(limit.asks ? "askAdmin" : onRaised ? "raiseGoOn" : "raise")}
            </Button>
          </Explained>
          {!typed && (
            <Explained info={tips("limit.other")}>
              <Button size="compact-sm" variant="default" onClick={() => setTyped({})}>
                {t("other")}
              </Button>
            </Explained>
          )}
          <Explained info={tips("limit.keep")}>
            <Button
              size="compact-sm"
              variant="default"
              loading={answer.isPending && chosen === false}
              disabled={answer.isPending}
              data-reason-shown
              onClick={() => say(false)}
            >
              {t("keep")}
            </Button>
          </Explained>
        </div>
      </div>
    </div>
  );
}
