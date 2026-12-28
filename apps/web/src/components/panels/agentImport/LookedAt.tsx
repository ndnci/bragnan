"use client";

import { Button, Loader } from "@mantine/core";
import { IconMessage, IconSparkles } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { useOffered } from "@/lib/access";
import { useAskAgentImport, type AgentImport } from "@/lib/api";
import { useUi } from "@/lib/store";
import { Markdown } from "../../Markdown";
import { useNotify } from "../ui";

/** The switch of the instance (contracts/features.json). */
export const ASSISTANT = "import_assistant";

/** Asks Bragnan to look at an import that waits, or to finish the work of one that is done, in the person's language. */
export function useLooks() {
  const t = useTranslations("agentImports");
  const offered = useOffered(ASSISTANT);
  const ask = useAskAgentImport();
  const words = (item: Pick<AgentImport, "platform">, stage: "before" | "after") =>
    t(`look.${stage}.ask`, { platform: t(`platforms.${item.platform}`) });
  return {
    offered,
    asking: ask.isPending,
    words,
    ask: (item: AgentImport, onError?: (e: unknown) => void) =>
      ask.mutate(
        { id: item.id, text: words(item, item.status === "done" ? "after" : "before") },
        { onError },
      ),
  };
}

/**
 * What Bragnan says of an import (ADR-0233): above the list, before anything is imported, whether all of it will work
 * here; afterwards, how far it is with the rest of the work.
 */
export function LookedAt({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports.look");
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const looks = useLooks();
  const stage = item.status === "done" ? "after" : "before";
  // The conversation that looked before is not yet the one that finishes.
  const began = stage === "before" ? Boolean(item.run_id) : Boolean(item.asked?.then);
  const said = stage === "before" ? item.summary : null;
  const request = item.run_id;
  if (!looks.offered && !request) return null;

  const buttons = (
    <div className="flex flex-wrap gap-2">
      {request && (
        <Button
          size="xs"
          variant="default"
          leftSection={<IconMessage size={14} aria-hidden="true" />}
          onClick={() => go({ panel: null, request })}
        >
          {t("open")}
        </Button>
      )}
      {looks.offered && !item.busy && !said && !(began && stage === "after") && (
        <Button
          size="xs"
          leftSection={<IconSparkles size={14} aria-hidden="true" />}
          loading={looks.asking}
          onClick={() => looks.ask(item, notify.error)}
        >
          {t(began ? "again" : `${stage}.offer`)}
        </Button>
      )}
    </div>
  );
  const box = (content: ReactNode) => (
    <section
      aria-label={t("title")}
      data-testid="import-looked-at"
      className="flex flex-col gap-3 rounded-2xl border border-line bg-surface p-3"
    >
      <h4 className="m-0 flex items-center gap-2 text-[13px] font-semibold">
        <IconSparkles size={16} className="text-accent" aria-hidden="true" />
        {t("title")}
      </h4>
      {content}
      {buttons}
    </section>
  );
  const line = (text: string) => <p className="m-0 text-[13px]">{text}</p>;
  return box(
    <>
      {said && <Markdown source={said} className="text-[13px]" />}
      {item.busy ? (
        <p className="m-0 flex items-center gap-2 text-[13px] text-muted" role="status">
          <Loader size={14} aria-hidden="true" />
          {t(`${stage}.busy`)}
        </p>
      ) : (
        !said && line(t(began ? `${stage}.over` : `${stage}.offerHint`))
      )}
    </>,
  );
}
