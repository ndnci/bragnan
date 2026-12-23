"use client";

import { CloseButton } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { durationSeconds, type ActivityStep } from "@/lib/activityGraph";
import { formatMoney } from "@bragnan/client/money";
import { StepCodeView } from "./StepCode";
import { useToolTitle } from "@/lib/tools";

/** Details of the selected step (or of every call in a group of repeated tool calls). */
export function StepInspector({
  steps,
  currency,
  onClose,
}: {
  steps: ActivityStep[];
  currency: string | null;
  onClose: () => void;
}) {
  const t = useTranslations("activity");
  const tr = useTranslations("run");
  const tc = useTranslations("common");
  const format = useFormatter();
  const title = useToolTitle();
  const first = steps[0];
  if (!first) return null;

  return (
    <section
      aria-labelledby="activity-step-title"
      className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <h4 id="activity-step-title" className="m-0 truncate text-sm font-semibold">
            {title(first.tool, first.title) || t(`kind.${first.kind}`)}
          </h4>
          <p className="m-0 mt-1 text-xs text-muted">
            {steps.length > 1 ? t("calls", { count: steps.length }) : t("inspector")}
          </p>
        </div>
        <CloseButton size="sm" aria-label={tc("close")} onClick={onClose} />
      </div>
      <ol className="m-0 flex list-none flex-col gap-3 p-0">
        {steps.map((s) => {
          const seconds = durationSeconds(s);
          const tokens = s.tokens_in + s.tokens_out;
          return (
            <li key={s.id}>
              <dl className="m-0 grid grid-cols-[110px_1fr] gap-x-3 gap-y-1 text-xs">
                <dt className="text-muted">{t("fields.kind")}</dt>
                <dd className="m-0">{t(`kind.${s.kind}`)}</dd>
                <dt className="text-muted">{t("fields.status")}</dt>
                <dd className="m-0">{tr(`stepStatus.${s.status}`)}</dd>
                {s.tool && (
                  <>
                    <dt className="text-muted">{t("fields.tool")}</dt>
                    <dd className="m-0 font-mono">{s.tool}</dd>
                  </>
                )}
                {s.model && (
                  <>
                    <dt className="text-muted">{t("fields.model")}</dt>
                    <dd className="m-0">{s.model}</dd>
                  </>
                )}
                {seconds !== null && (
                  <>
                    <dt className="text-muted">{t("fields.duration")}</dt>
                    <dd className="m-0">{t("seconds", { seconds })}</dd>
                  </>
                )}
                {tokens > 0 && (
                  <>
                    <dt className="text-muted">{t("fields.usage")}</dt>
                    <dd className="m-0">
                      {t("tokens", { count: tokens })}
                      {currency && s.cost_micros > 0 && (
                        <> · {formatMoney(format, s.cost_micros, currency)}</>
                      )}
                    </dd>
                  </>
                )}
                {s.summary && (
                  <>
                    <dt className="text-muted">{t("fields.summary")}</dt>
                    <dd className="m-0 whitespace-pre-wrap break-words">{s.summary}</dd>
                  </>
                )}
              </dl>
              {s.code && <StepCodeView code={s.code} />}
            </li>
          );
        })}
      </ol>
    </section>
  );
}
