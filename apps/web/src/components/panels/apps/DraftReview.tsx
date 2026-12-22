"use client";

import { Alert, Button, Loader } from "@mantine/core";
import { IconShieldSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { DisabledReason, InfoBadge } from "@/components/Explain";
import { useReviewAppDraft, type AppDraft, type AppDraftReview } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { useNotify } from "../ui";

const COLORS: Record<string, string> = { critical: "red", high: "orange", medium: "yellow", low: "gray" };

/** Why a draft cannot be sent to the catalog yet, as a key of `drafts.review.blocked`. */
export function reviewBlocks(d: Pick<AppDraft, "review">): string | null {
  if (!d.review) return "needed";
  if (d.review.state !== "done") return d.review.state;
  return d.review.blocks ? "critical" : null;
}

/**
 * The security review of a draft (ADR-0115): starting it, following it, and what it found. Shown on
 * the draft and where it is published.
 */
export function DraftReview({ draft }: { draft: AppDraft }) {
  const t = useTranslations("drafts.review");
  const td = useTranslations("drafts");
  const notify = useNotify();
  const start = useReviewAppDraft();
  const r = draft.review;
  const running = r?.state === "running";
  const off = !draft.built ? td("needsBuild") : draft.secret_lines.length > 0 ? td("holdsSecrets") : null;
  return (
    <div className="flex flex-col gap-3">
      {running ? (
        <p className="m-0 flex items-center gap-2 text-sm" role="status">
          <Loader size="xs" aria-hidden="true" />
          {t("running")}
        </p>
      ) : (
        r && <Outcome review={r} />
      )}
      {!running && (
        <div className="flex flex-col gap-1">
          <DisabledReason reason={off} className="inline-flex self-start">
            <Button
              size="compact-sm"
              variant={r ? "default" : "filled"}
              leftSection={<IconShieldSearch size={14} aria-hidden="true" />}
              disabled={off !== null}
              loading={start.isPending}
              onClick={() => start.mutate(draft.id, { onError: notify.error })}
            >
              {t(r ? "again" : "start")}
            </Button>
          </DisabledReason>
          <span className="text-xs text-muted">{t("cost")}</span>
        </div>
      )}
    </div>
  );
}

function Outcome({ review }: { review: AppDraftReview }) {
  const t = useTranslations("drafts.review");
  const ago = useRelativeTime();
  if (review.state === "failed")
    return (
      <Alert color="yellow" title={t("failedTitle")}>
        {t(`problems.${review.problem ?? "failed"}`)}
      </Alert>
    );
  return (
    <>
      {review.blocks && (
        <Alert color="red" title={t("criticalTitle")}>
          {t("criticalBody")}
        </Alert>
      )}
      <p className="m-0 text-xs text-muted">
        {t(review.findings.length === 0 ? "clean" : "read", { files: review.files, when: ago(review.at) })}
      </p>
      {review.findings.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {review.findings.map((f, i) => (
            <li key={i} className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2">
              <InfoBadge
                info={t(`severityInfo.${f.severity}`)}
                size="xs"
                variant="light"
                className="mt-0.5 shrink-0"
                color={COLORS[f.severity]}
              >
                {t(`severity.${f.severity}`)}
              </InfoBadge>
              <span className="min-w-0 flex-1">
                <span className="block text-sm">{t(`topics.${f.topic}`)}</span>
                <span className="block text-xs text-muted">
                  {f.code ? t(`codes.${f.code}`, { value: f.detail }) : f.detail}
                </span>
                {f.path && (
                  <span className="block text-xs break-all text-muted">
                    {f.line ? t("where", { path: f.path, line: f.line }) : f.path}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
