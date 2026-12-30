"use client";

import { Anchor, Progress } from "@mantine/core";
import type { Schemas } from "@bragnan/sdk";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useId } from "react";
import { useProviderLeft } from "@/lib/api";
import { Alert } from "../Alert";

type Limit = Schemas["ProviderLimit"];
type Credit = Schemas["ProviderCredit"];

/** From this part used on, the bar warns. */
const NEARLY = 0.8;
const DAY_MS = 24 * 3600 * 1000;
/** What a Token Pass covers with each model: it changes, and the service gives it nowhere else. */
const PASS_PAGE = "https://vercel.com/docs/ai-gateway/token-pass";

/** What the service says is left with this key (ADR-0252). Nothing at all when it says nothing. */
export function ProviderLeft({ id, pass }: { id: string; /** Its plan is a Token Pass. */ pass: boolean }) {
  const t = useTranslations("settings.models.left");
  const left = useProviderLeft(id).data;
  const money = useMoney();
  if (!left || (!left.credit && left.limits.length === 0)) return null;
  return (
    <div className="mt-3 flex flex-col gap-2.5" data-testid="provider-left">
      {left.exhausted && (
        <Alert color="red" title={t("exhaustedTitle")}>
          {t("exhausted")}
        </Alert>
      )}
      {left.limits.map((l) => (
        <Bar key={l.span} limit={l} />
      ))}
      {pass && left.limits.length > 0 && (
        <p className="m-0 text-xs text-muted">
          {t("passCounts")}{" "}
          <Anchor href={PASS_PAGE} target="_blank" rel="noreferrer" size="xs">
            {t("passPage")}
          </Anchor>
        </p>
      )}
      {left.credit && (
        <p className="m-0 flex flex-wrap justify-between gap-x-3 text-xs">
          <span className="text-muted">{t("credit")}</span>
          <span className="tabular-nums">{money(left.credit)}</span>
        </p>
      )}
    </div>
  );
}

function useMoney() {
  const format = useFormatter();
  return (c: Credit) => format.number(c.amount, { style: "currency", currency: c.currency });
}

function Bar({ limit: l }: { limit: Limit }) {
  const t = useTranslations("settings.models.left");
  const format = useFormatter();
  const now = useNow();
  const money = useMoney();
  const name = useId();
  const at = l.resets_at ? new Date(l.resets_at) : null;
  // The hour alone would leave a question for one that is days away.
  const soon = at && at.getTime() - now.getTime() < DAY_MS;
  const when =
    at &&
    at > now &&
    format.dateTime(at, soon ? { hour: "numeric", minute: "2-digit" } : { day: "numeric", month: "long" });
  const part = format.number(Math.floor(l.used * 100) / 100, { style: "percent" });
  return (
    <div className="flex flex-col gap-1 text-xs">
      <p className="m-0 flex flex-wrap justify-between gap-x-3">
        <span id={name} className="text-muted">
          {t(`span.${l.span as "plan"}`)}
        </span>
        <span className="tabular-nums">
          {l.left ? t("leftUsed", { left: money(l.left), part }) : t("used", { part })}
        </span>
      </p>
      <Progress.Root size="sm">
        <Progress.Section
          value={l.used * 100}
          color={l.used >= 1 ? "red" : l.used >= NEARLY ? "yellow" : "accent"}
          aria-labelledby={name}
        />
      </Progress.Root>
      {when && <p className="m-0 text-muted">{t(soon ? "renewsAt" : "renewsOn", { when })}</p>}
    </div>
  );
}
