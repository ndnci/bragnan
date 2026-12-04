"use client";

import { Button } from "@mantine/core";
import { IconAlertTriangle } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect } from "react";
import { useRunStream, isTerminal } from "@/lib/runStream";
import { useUi } from "@/lib/store";

/**
 * The contextual result surface for the current request: the user's words, then the agent's
 * answer as it streams. Plain text only (no HTML injection); whitespace and line breaks kept.
 */
export function RunResult({
  runId,
  question,
  agentName,
  onPhase,
}: {
  runId: string;
  question: string;
  agentName: string;
  onPhase: (terminal: boolean) => void;
}) {
  const t = useTranslations("run");
  const view = useRunStream(runId);
  const openPanel = useUi((s) => s.openPanel);
  const done = isTerminal(view.phase);

  useEffect(() => onPhase(done), [done, onPhase]);

  const needsModels = view.error && ["no_model_provider", "no_model_selected"].includes(view.error.code);

  return (
    <section
      aria-live="polite"
      aria-busy={!done}
      className="mt-5 flex min-h-0 w-[min(680px,92vw)] flex-col rounded-[20px] border border-line bg-surface/80 px-5 py-4 text-left shadow-[var(--shadow)] backdrop-blur"
    >
      <p className="m-0 text-xs text-muted">
        <span className="font-medium">{t("you")}</span> ·{" "}
        <span className="whitespace-pre-wrap">{question}</span>
      </p>
      <div className="mt-3 min-h-0 overflow-y-auto pr-1">
        <p className="m-0 mb-1 text-xs font-medium text-accent">{t("agent", { name: agentName })}</p>
        {view.text ? (
          <p className="m-0 whitespace-pre-wrap text-[15px] leading-relaxed" data-testid="agent-reply">
            {view.text}
          </p>
        ) : (
          !done && <p className="m-0 text-sm text-muted">{t("thinking")}</p>
        )}
        {view.phase === "cancelled" && <p className="m-0 mt-2 text-xs text-muted">{t("stopped")}</p>}
        {view.phase === "failed" && (
          <div role="alert" className="mt-2 flex items-start gap-2 text-sm text-danger">
            <IconAlertTriangle size={18} aria-hidden="true" className="mt-0.5 shrink-0" />
            <div>
              <p className="m-0 font-medium">{t("failed")}</p>
              {view.error && <p className="m-0 mt-0.5 text-muted">{view.error.message}</p>}
              {needsModels && (
                <Button size="compact-sm" variant="light" mt="xs" onClick={() => openPanel("settings")}>
                  {t("openModels")}
                </Button>
              )}
            </div>
          </div>
        )}
      </div>
      {done && view.model && view.phase === "succeeded" && (
        <p className="m-0 mt-2 text-[11px] text-muted">
          {t("usage", { model: view.model, tokens: view.tokens })}
        </p>
      )}
    </section>
  );
}
