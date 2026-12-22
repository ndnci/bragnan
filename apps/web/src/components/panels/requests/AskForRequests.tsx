"use client";

import { Alert, Button, Loader, Textarea } from "@mantine/core";
import { IconPlayerStop, IconSparkles } from "@tabler/icons-react";
import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useAgentReady, useCancelRun } from "@/lib/api";
import { fittingRequests, useFindRequests } from "@/lib/requests";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { SubmitButton } from "../../Explain";
import { Empty, useNotify } from "../ui";
import { FoundRow } from "./FoundRow";

const ASKED = ["runs", "finding"];

interface Asked {
  id: string;
  question: string;
}

/** Looks for a request the person describes in their own words; the assistant reads and says why each fits. */
export function AskForRequests() {
  const t = useTranslations("allRequests");
  const notify = useNotify();
  const qc = useQueryClient();
  const agent = useAgentReady();
  const find = useFindRequests();
  // Kept while the person looks at what was found: coming back shows the same list.
  const asked = useQuery<Asked>({ queryKey: ASKED, queryFn: skipToken, gcTime: 3_600_000 }).data;
  const [question, setQuestion] = useState(asked?.question ?? "");
  const missing = !agent.loading && !agent.ready;
  const words = question.trim();
  return (
    <div className="flex flex-col gap-4">
      <form
        className="flex flex-col items-start gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (!words || missing || find.isPending) return;
          find.mutate(words, {
            onSuccess: ({ run }) => qc.setQueryData<Asked>(ASKED, { id: run.id, question: words }),
            onError: notify.error,
          });
        }}
      >
        <Textarea
          data-autofocus
          className="w-full"
          label={t("findLabel")}
          description={t("findAbout")}
          placeholder={t("findExample")}
          autosize
          minRows={2}
          maxRows={6}
          maxLength={2000}
          value={question}
          onChange={(e) => setQuestion(e.currentTarget.value)}
        />
        <SubmitButton
          size="xs"
          leftSection={<IconSparkles size={14} aria-hidden="true" />}
          loading={find.isPending}
          disabled={!words || missing}
          reason={missing ? t("findOff") : undefined}
        >
          {t("findAsk")}
        </SubmitButton>
      </form>
      {asked && <Finding key={asked.id} id={asked.id} />}
    </div>
  );
}

function Finding({ id }: { id: string }) {
  const t = useTranslations("allRequests");
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const run = useRunStream(id);
  const stop = useCancelRun();
  const over = isTerminal(run.phase);
  const { found, rest } = fittingRequests(run.text);
  return (
    <section className="flex flex-col gap-2" aria-label={t("found")} aria-busy={!over}>
      {!over && (
        <div className="flex items-center gap-3 text-sm text-muted">
          <Loader size={16} aria-hidden="true" />
          <span role="status" className="flex-1">
            {t(run.cancelRequested ? "stopping" : "finding")}
          </span>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconPlayerStop size={14} aria-hidden="true" />}
            loading={stop.isPending || run.cancelRequested}
            onClick={() => stop.mutate(id, { onError: notify.error })}
          >
            {t("stop")}
          </Button>
        </div>
      )}
      {found.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {found.map((f) => (
            <FoundRow key={f.id} title={f.title} onOpen={() => go({ panel: null, request: f.id })}>
              {f.why}
            </FoundRow>
          ))}
        </ul>
      )}
      {run.phase === "failed" && (
        <Alert color="red" variant="light" title={t("findFailed")}>
          {run.error?.message}
        </Alert>
      )}
      {run.phase === "cancelled" && <p className="m-0 text-sm text-muted">{t("stopped")}</p>}
      {run.phase === "succeeded" && found.length === 0 && <Empty>{rest || t("noneFound")}</Empty>}
    </section>
  );
}
