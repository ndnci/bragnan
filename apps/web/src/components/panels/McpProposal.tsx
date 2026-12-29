"use client";

import { Button, PasswordInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconPlugConnected } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  goToSignIn,
  useApproveMcpServer,
  useDeleteMcpServer,
  useMcpServers,
  useMcpSignInAgain,
  type McpServer,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { useNotify } from "./ui";
import { saidHere } from "@/lib/errors";

/** Failures a server check can report (field `url` or `token`). */
const FAILURES = new Set([
  "invalid",
  "not_allowed",
  "unreachable",
  "unauthorized",
  "not_mcp",
  "unsupported_version",
  "too_large",
  "timeout",
  "refused",
  "not_oauth",
  "no_pkce",
  "no_registration",
  "invalid_response",
  "not_agent",
  "agent_version",
  "elsewhere",
]);

/** Failures that read differently for an agent outside: it is no MCP server. */
const AGENT_FAILURES = new Set(["unreachable", "unauthorized", "timeout", "refused"]);

/** Failures only a program (stdio) can report, or that read differently for one. */
const PROGRAM_FAILURES = new Set(["invalid", "stopped", "no_sandbox", "busy", "not_mcp", "timeout"]);

export function useMcpFailure() {
  const t = useTranslations("mcp");
  return (code: string, what: "server" | "program" | "agent" = "server") =>
    what === "program" && PROGRAM_FAILURES.has(code)
      ? t(`programErrors.${code}`)
      : what === "agent" && AGENT_FAILURES.has(code)
        ? t(`agent.errors.${code}`)
        : FAILURES.has(code)
          ? t(`errors.${code}`)
          : null;
}

/** Goes to the sign-in of a server that works without an account and offers one. */
export function McpSignInOffer({ server: s }: { server: McpServer }) {
  const t = useTranslations("mcp");
  const notify = useNotify();
  const signIn = useMcpSignInAgain();
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-lg border border-line p-3">
      <p className="words m-0 text-xs">{t("signIn.offered")}</p>
      <Button
        size="compact-sm"
        loading={signIn.isPending}
        onClick={() => signIn.mutate(s.id, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error })}
      >
        {t("signIn.button")}
      </Button>
    </div>
  );
}

/**
 * A server the assistant proposes (ADR-0185): where it is, why, and the decision. Connecting it goes to its
 * sign-in when it has one; a token is asked here, only when the server wants one.
 */
export function McpProposalCard({ server: s }: { server: McpServer }) {
  const t = useTranslations("mcp");
  const notify = useNotify();
  const failure = useMcpFailure();
  const approve = useApproveMcpServer();
  const signIn = useMcpSignInAgain();
  const decline = useDeleteMcpServer();
  const [asking, setAsking] = useState(false);
  const [token, setToken] = useState("");
  const [trouble, setTrouble] = useState<string | null>(null);
  if (!s.proposal) return null;

  const failed = (error: unknown) => {
    const code = error instanceof ApiError ? error.fields[0]?.code : undefined;
    if (!code) {
      notify.error(error);
      return;
    }
    saidHere(error);
    // Refused without a token: it wants one, which is not a mistake of the person.
    const wantsToken = code === "unauthorized" || code === "not_oauth" || code === "no_registration";
    if (wantsToken && !asking) {
      setAsking(true);
      setTrouble(null);
    } else setTrouble(failure(code) ?? t("errors.refused"));
  };
  const connect = () => {
    setTrouble(null);
    approve.mutate(
      { id: s.id, body: { token: asking ? token.trim() || null : null } },
      {
        onSuccess: () => notify.saved(t("proposed.connected", { name: s.name })),
        onError: (error) => {
          if (error instanceof ApiError && error.fields.some((f) => f.code === "sign_in_required")) {
            saidHere(error);
            signIn.mutate(s.id, { onSuccess: (r) => goToSignIn(r.url), onError: failed });
          } else failed(error);
        },
      },
    );
  };

  return (
    <li className="rounded-xl border border-yellow-500/50 bg-surface px-3 py-3">
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          connect();
        }}
      >
        <div className="flex items-start gap-3">
          <IconPlugConnected size={20} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
          <div className="min-w-0 flex-1">
            <b className="text-[13px] font-medium">{s.name}</b>
            <small className="block break-all text-[11px] text-muted">{s.url}</small>
            <p className="m-0 mt-1 text-xs">{s.proposal.reason}</p>
            <p className="m-0 mt-1 text-xs text-muted">{t("risks")}</p>
          </div>
        </div>
        {s.proposal.outside && (
          <Alert color="yellow" variant="light" p="xs">
            <span className="text-xs">{t("proposed.outside")}</span>
          </Alert>
        )}
        {asking && (
          <PasswordInput
            label={t("proposed.token", { name: s.name })}
            description={t("tokenHint")}
            autoComplete="off"
            data-autofocus
            required
            value={token}
            onChange={(e) => setToken(e.currentTarget.value)}
          />
        )}
        {trouble && (
          <Alert color="red" variant="light" p="xs" role="alert">
            <span className="text-xs">{trouble}</span>
          </Alert>
        )}
        <div className="flex flex-wrap gap-2">
          <Button type="submit" size="compact-sm" loading={approve.isPending || signIn.isPending}>
            {t("proposed.connect")}
          </Button>
          <Button
            size="compact-sm"
            variant="default"
            loading={decline.isPending}
            onClick={() => decline.mutate(s.id, { onError: notify.error })}
          >
            {t("proposed.decline")}
          </Button>
        </div>
      </form>
    </li>
  );
}

/** Under the answer in which the assistant proposed a server: the decision, then where it stands. */
export function McpReview({ id }: { id: string }) {
  const t = useTranslations("mcp");
  const { data } = useMcpServers();
  const openSettings = useUi((s) => s.openSettings);
  if (!data) return null;
  const s = data.servers.find((x) => x.id === id);
  if (s?.proposal)
    return (
      <section aria-label={t("proposed.title")} data-testid="mcp-review" data-decide="" className="shrink-0">
        <ul className="m-0 list-none p-0">
          <McpProposalCard server={s} />
        </ul>
      </section>
    );
  return (
    <div className="flex flex-col gap-3 rounded-2xl border border-line bg-bg px-4 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className="words">
          {s ? t("proposed.connected", { name: s.name }) : t("proposed.declined")}
        </span>
        {s && (
          <Button size="compact-xs" variant="light" onClick={() => openSettings("mcp")}>
            {t("proposed.open")}
          </Button>
        )}
      </div>
      {s?.sign_in_offered && <McpSignInOffer server={s} />}
    </div>
  );
}
