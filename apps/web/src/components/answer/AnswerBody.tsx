"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { withoutChoices, type RunStep, type RunStopped, type RunView } from "@/lib/runStream";
import { ApiReview } from "../panels/ApisSettings";
import { McpReview } from "../panels/McpProposal";
import { ScriptReview } from "../panels/automations/Script";
import { Created } from "../run/Created";
import { PicturesNote } from "../run/ModelTrouble";
import { ProposalReview } from "../run/Proposal";
import { ServerScreen } from "../run/ServerScreen";
import { SiteRefused } from "../run/SiteRefused";
import { Markdown } from "../Markdown";
import { AnswerValues } from "./context";

/** What the steps of a request made that the answer shows: each one once. */
function madeBy(steps: readonly RunStep[]) {
  // Automations whose program the assistant wrote in this request.
  const scripts = [
    ...new Set(
      steps
        .filter(
          (s) =>
            s.status === "succeeded" &&
            s.subject?.kind === "automation" &&
            (s.tool === "create_automation_script" || s.tool === "update_automation_script"),
        )
        .map((s) => s.subject?.id ?? ""),
    ),
  ].filter(Boolean);
  // The APIs it proposed to connect, or to change (ADR-0089).
  const apis = new Map<string, boolean>();
  for (const s of steps) {
    if (s.status !== "succeeded" || s.subject?.kind !== "api" || !s.subject.id) continue;
    if (s.tool === "api_connect") apis.set(s.subject.id, true);
    else if (s.tool === "api_update" && !apis.has(s.subject.id)) apis.set(s.subject.id, false);
  }
  // The MCP servers it proposed to connect (ADR-0185).
  const servers = [
    ...new Set(
      steps
        .filter(
          (s) => s.status === "succeeded" && s.tool === "connect_mcp_server" && s.subject?.kind === "mcp",
        )
        .map((s) => s.subject?.id ?? ""),
    ),
  ].filter(Boolean);
  // The settings it proposed to change (ADR-0140).
  const proposals = [
    ...new Set(
      steps
        .filter((s) => s.status === "succeeded" && s.subject?.kind === "proposal")
        .map((s) => s.subject?.id ?? ""),
    ),
  ].filter(Boolean);
  // The screens of connected servers, in the order of their calls (ADR-0165).
  const screens = steps.flatMap((s) =>
    s.status === "succeeded" && s.subject?.kind === "mcp_screen" ? [s.subject.id] : [],
  );
  // Sites that refused the server's address, one card each, three at most (ADR-0137).
  const refusedSites = [
    ...new Set(
      steps.flatMap((s) =>
        s.status === "failed" && s.subject?.kind === "refused_site" ? [s.subject.id] : [],
      ),
    ),
  ].slice(0, 3);
  return { scripts, apis, servers, proposals, screens, refusedSites };
}

/** Whether there is something to read, or to decide, in the answer of a request. */
export function isAnswered(view: RunView): boolean {
  const { scripts, apis, servers, proposals, screens } = madeBy(view.steps);
  return (
    view.text !== "" ||
    scripts.length > 0 ||
    apis.size > 0 ||
    servers.length > 0 ||
    proposals.length > 0 ||
    screens.length > 0 ||
    view.created.length > 0
  );
}

/** The answer of a request: its words, what was made, and what waits for the person's decision. */
export function AnswerBody({
  runId,
  view,
  done,
  onAsk,
  onRetry,
  asking,
  over = false,
}: {
  runId: string;
  view: RunView;
  done: boolean;
  /** Sends the next message of this conversation. */
  onAsk: (text: string) => void;
  /** Asks the same thing again, once it is over. */
  onRetry?: () => void;
  asking: boolean;
  /** Something else was asked after it: it no longer proposes to go on from there. */
  over?: boolean;
}) {
  const { scripts, apis, servers, proposals, screens, refusedSites } = madeBy(view.steps);
  const stopped = view.phase === "succeeded" ? view.stopped : null;
  const retry = done ? onRetry : undefined;
  return (
    <>
      {view.text && (
        <div data-testid="agent-reply">
          <AnswerValues id={runId} ask={onAsk} asking={asking} written={done}>
            <Markdown
              views
              writing={!done}
              source={over ? view.text : withoutChoices(view.text, stopped?.choices ?? [])}
              className="answer-text"
            />
          </AnswerValues>
        </div>
      )}
      <Created media={view.created} />
      {screens.map((id) => (
        <ServerScreen key={id} id={id} />
      ))}
      {/* A program the assistant wrote waits for the person's approval, under the reply that
          presents it (ADR-0066). */}
      {scripts.map((id) => (
        <ScriptReview key={id} automationId={id} inChat />
      ))}
      {[...apis].map(([id, proposed]) => (
        <ApiReview key={id} id={id} proposed={proposed} />
      ))}
      {servers.map((id) => (
        <McpReview key={id} id={id} />
      ))}
      {proposals.map((id) => (
        <ProposalReview key={id} id={id} onAsk={onAsk} asking={asking} />
      ))}
      {view.unseen && <PicturesNote unseen={view.unseen} onRetry={retry} asking={asking} />}
      {refusedSites.map((site) => (
        <SiteRefused key={site} site={site} onRetry={retry} />
      ))}
      {stopped && !over && <GoOn stopped={stopped} onAsk={onAsk} asking={asking} />}
    </>
  );
}

/** It stopped before its end: the answers it offers, or asking it to go on from there. */
function GoOn({
  stopped,
  onAsk,
  asking,
}: {
  stopped: RunStopped;
  onAsk: (text: string) => void;
  asking: boolean;
}) {
  const t = useTranslations("run");
  const [picked, setPicked] = useState<string | null>(null);
  const answers = stopped.choices.length > 0 ? stopped.choices : [t("goOn")];
  return (
    <div role="group" aria-label={t("goOnLabel")} className="flex flex-wrap gap-2" data-testid="run-go-on">
      {answers.map((a) => (
        <Button
          key={a}
          size="sm"
          radius="xl"
          variant="light"
          loading={asking && picked === a}
          className="h-auto max-w-full py-1.5"
          styles={{
            label: { whiteSpace: "normal", overflow: "visible", lineHeight: 1.35, textAlign: "start" },
          }}
          onClick={() => {
            if (asking) return;
            setPicked(a);
            onAsk(a);
          }}
        >
          <span dir="auto">{a}</span>
        </Button>
      ))}
    </div>
  );
}
