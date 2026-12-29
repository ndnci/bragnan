"use client";

import { liveProblem, repairedBy, type LiveProblem } from "@bragnan/client/live";
import type { FormValue } from "@bragnan/client/views";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { Button, useDirection } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconCheck } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useContext, useState } from "react";
import { confirmAction } from "../Confirm";
import { usePressButton } from "@/lib/live";
import { useUi } from "@/lib/store";
import { useNotify } from "../panels/ui";
import { useAnswer, WrittenAs } from "./context";
import { Explained } from "../Explain";
import { saidHere } from "@/lib/errors";

export type Outcome =
  { done: string } | { problem: LiveProblem; api: string; said: string | null; title: string };

interface Button_ {
  label: string;
  /** The name of its connection, as the answer writes it. */
  api: string;
  item?: number;
  action: number;
  values?: Record<string, FormValue>;
}

/**
 * A button that sends to an API the person connected (ADR-0138). The server finds what it sends in the
 * answer; this says where it goes before the first time, and what came of it.
 */
export function useSend() {
  const t = useTranslations("views.live");
  const { id, written } = useAnswer();
  const view = useContext(WrittenAs);
  const press = usePressButton(id);
  const qc = useQueryClient();
  const notify = useNotify();
  const [outcome, setOutcome] = useState<Outcome | null>(null);

  const send = async ({ label, api, values = {}, ...button }: Button_) => {
    if (!view) return false;
    setOutcome(null);
    const body = {
      name: view.name,
      body: view.body,
      read_at: view.readAt,
      // What the generator writes for an object of any fields.
      values: values as Record<string, never>,
      ...button,
    };
    try {
      let pressed = await press.mutateAsync({ ...body, approve: false });
      const name = pressed.api?.name ?? api;
      if (pressed.state === "ask") {
        const yes = await confirmAction({
          title: t("sendTitle", { api: name }),
          message: <Leaves pressed={pressed} />,
          confirmLabel: label,
          danger: pressed.every_time,
        });
        if (!yes) return false;
        pressed = await press.mutateAsync({ ...body, approve: true });
      }
      const problem = liveProblem(pressed.problem);
      if (pressed.state !== "done") {
        setOutcome({ problem: problem ?? "refused", api: name, said: pressed.said ?? null, title: label });
        return false;
      }
      setOutcome({ done: pressed.done ?? t("sentTo", { api: name }) });
      return true;
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) {
        saidHere(e);
        void qc.invalidateQueries({ queryKey: ["live", id] });
        notify.warn(t("changed"));
      } else notify.error(e);
      return false;
    }
  };
  return {
    send,
    sending: press.isPending,
    outcome,
    forget: () => setOutcome(null),
    /** Why nothing can be sent from here. */
    off: !id || !view ? "readOnly" : !written ? "unfinished" : null,
  } as const;
}

/** Where it goes and what leaves, before the person agrees. */
function Leaves({ pressed }: { pressed: Schemas["AnswerButtonPressed"] }) {
  const t = useTranslations("views.live");
  return (
    <div className="flex flex-col gap-2">
      <code className="[overflow-wrap:anywhere]" dir="ltr">
        {pressed.asks}
      </code>
      {pressed.fields.length > 0 && (
        <p className="m-0">{t("sendFields", { fields: pressed.fields.join(", ") })}</p>
      )}
      <p className="m-0">{t("sendWritten")}</p>
      <p className="m-0 text-muted">{t(pressed.every_time ? "sendEach" : "sendOnce")}</p>
    </div>
  );
}

/** What came of a press, under the button. */
export function Came({ outcome }: { outcome: Outcome | null }) {
  const t = useTranslations("views.live");
  const { dir } = useDirection();
  if (!outcome) return null;
  if ("done" in outcome)
    return (
      <Alert
        dir={dir}
        color="teal"
        variant="light"
        role="status"
        p="xs"
        icon={<IconCheck size={16} aria-hidden="true" />}
      >
        <span dir="auto" className="[overflow-wrap:anywhere]">
          {outcome.done}
        </span>
      </Alert>
    );
  return (
    <Alert dir={dir} color="yellow" variant="light" p="xs">
      <div className="flex flex-col items-start gap-2 [overflow-wrap:anywhere]">
        <span>
          {t(`problems.${outcome.problem}`, { api: outcome.api })}
          {outcome.said && <> {t("said", { api: outcome.api, said: outcome.said })}</>}
        </span>
        <Repair problem={outcome.problem} say={t("fixSaySend", { title: outcome.title, api: outcome.api })} />
      </div>
    </Alert>
  );
}

/** The way out of a problem: the screen that repairs it, or the assistant that wrote the view. */
export function Repair({ problem, say }: { problem: LiveProblem; say: string }) {
  const tips = useTranslations("tips");
  const t = useTranslations("views.live");
  const { ask, asking } = useAnswer();
  const openSettings = useUi((s) => s.openSettings);
  const by = repairedBy(problem);
  if (!by || (by === "assistant" && !ask)) return null;
  return (
    <Explained info={tips(by === "assistant" ? "repairView.assistant" : "repairView.other")}>
      <Button
        size="compact-sm"
        variant="light"
        color="accent"
        disabled={by === "assistant" && asking}
        data-reason-shown
        onClick={() => (by === "assistant" ? ask?.(say) : openSettings(by))}
      >
        {t(by === "assistant" ? "fix" : by)}
      </Button>
    </Explained>
  );
}
