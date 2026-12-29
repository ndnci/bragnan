"use client";

import { Button, SegmentedControl } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconCircleDashed,
  IconCircleMinus,
  IconCircleOff,
  IconDownload,
  IconHelpCircle,
  IconRefresh,
  type Icon,
} from "@tabler/icons-react";
import { blockedOf, type BlockKind } from "@bragnan/client/blocks";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useCan } from "@/lib/access";
import {
  useAcceptCheck,
  useCloseIdleAccess,
  useDiagnostics,
  useHealth,
  useMe,
  useRecheckHealth,
  useRotateVaultKeys,
  type HealthCheck,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useFeatureWords } from "@/lib/features";
import { rich } from "@/lib/rich";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { BlockedNote } from "../run/BlockedNote";
import { PanelSkeleton, useNotify } from "./ui";
import { Explained } from "../Explain";

type Status = HealthCheck["status"];

const statusIcon: Record<Status, { icon: Icon; color: string }> = {
  critical: { icon: IconAlertTriangle, color: "text-danger" },
  warning: { icon: IconAlertTriangle, color: "text-warn" },
  unknown: { icon: IconHelpCircle, color: "text-muted" },
  off: { icon: IconCircleOff, color: "text-muted" },
  accepted: { icon: IconCircleMinus, color: "text-muted" },
  ok: { icon: IconCircleCheck, color: "text-ok" },
};

/** Settings section that fixes a check, when the fix is in the app. */
const actions: Partial<Record<string, { section: string; when: Status[]; label?: string }>> = {
  own_sign_in: { section: "security", when: ["warning"] },
  models: { section: "models", when: ["warning"] },
  budgets: { section: "limits", when: ["warning"] },
  email: { section: "outgoing", when: ["off"] },
  single_sign_on: { section: "signOn", when: ["off"] },
  updates: { section: "updates", when: ["warning", "unknown"] },
  voice: { section: "voices", when: ["warning"] },
  local_models: { section: "localModels", when: ["warning"] },
  backups: { section: "server", when: ["warning"] },
  malware_scan: { section: "server", when: ["warning", "off"] },
  code_sandbox: { section: "server", when: ["off"] },
  web_search: { section: "services", when: ["warning", "off"] },
  memory_search: { section: "memory", when: ["off"] },
  chat_apps: { section: "chatApps", when: ["off"] },
  own_access: { section: "sessions", when: ["warning"] },
  admins_sign_in: { section: "security", when: ["warning"] },
  assistant_freedom: { section: "autonomy", when: ["warning"] },
  sensitive_features: { section: "features", when: ["warning"] },
  new_accounts: { section: "signOn", when: ["warning"] },
  idle_accounts: { section: "members", when: ["warning"] },
  backup_secrecy: { section: "server", when: ["warning"] },
};

/** A second fix for another status of the same check. */
const otherActions: Partial<Record<string, { section: string; when: Status[]; label?: string }>> = {
  voice: { section: "server", when: ["off"], label: "actionOff" },
  local_models: { section: "localModels", when: ["off"], label: "actionOff" },
};

/** Why the code sandbox turned itself off, as its controller says (ADR-0127). */
type SandboxOff = {
  trouble: "refused" | "silent" | "image" | "no_gvisor";
  why: string;
  next_try?: number;
  left_running?: number;
};
type GivenUp = { kind: string; error: string | null; tries: number; since: number };

/** A limit that people often met, with what this server could take (ADR-0142). */
type LimitMet = {
  kind: string;
  times: number;
  limit: number | null;
  recommended: number | null;
  since: number;
};

const GIVEN_UP = ["mail", "embed", "python_runtime", "kit", "publications", "app_updates", "traces"] as const;

/** Which explanation to show: the status, or a finer case the facts reveal. */
function variant(c: HealthCheck): string {
  const f = c.facts as Record<string, unknown>;
  if (c.status === "unknown") return "unknown";
  if (c.id === "assistant_freedom" && c.status !== "ok")
    return f.people && f.rules ? "both" : f.people ? "people" : "rules";
  if (c.status === "accepted") return "warning";
  if (c.id === "backups")
    return f.by_host
      ? "byHost"
      : f.never
        ? "never"
        : f.failed
          ? "failed"
          : c.status === "warning"
            ? "old"
            : "ok";
  if (c.id === "database" && c.status === "critical") return "pending" in f ? "pending" : "down";
  if (c.id === "worker" && c.status === "critical") return f.never ? "never" : "silent";
  if (c.id === "https" && c.status === "ok" && f.local && !f.https) return "local";
  if (c.id === "code_sandbox" && c.status === "warning" && f.starts === false)
    return (f.off as SandboxOff | null)?.trouble ?? "stuck";
  if (c.id === "host" && c.status === "warning") return String(f.cause);
  if (c.id === "code_sandbox" && c.status === "warning" && f.browser_missing) return "browser";
  // This server's own sandbox is well: it is only about the others (ADR-0209).
  if (c.id === "code_sandbox" && c.status === "warning" && f.machines && f.isolation === "gvisor")
    return "machines";
  if (c.id === "code_sandbox" && c.status === "warning")
    return f.isolation ? "container" : f.reachable ? "engine" : "unreachable";
  if (c.id === "vault_keys" && c.status === "warning" && f.rotating) return "rotating";
  if (c.id === "voice" && c.status === "warning")
    return f.reachable === false ? "unreachable" : f.unfit ? "unfit" : "missing";
  if (c.id === "local_models" && c.status === "warning")
    return f.reachable === false ? "unreachable" : f.failed ? "failed" : "unfit";
  if (c.id === "local_models" && c.status === "ok" && f.installed === 0) return "empty";
  if (c.id === "memory_search" && f.preparing) return "preparing";
  return c.status;
}

/** What a check that Bragnan stopped trying says besides its explanation, and the button to try again. */
function Stopped({ check }: { check: HealthCheck }) {
  const tips = useTranslations("tips");
  const t = useTranslations("health");
  const format = useFormatter();
  const recheck = useRecheckHealth();
  const notify = useNotify();
  const facts = check.facts as { off?: SandboxOff | null; items?: GivenUp[] };
  const { off, items } = facts;
  const at = (seconds: number) =>
    format.dateTime(new Date(seconds * 1000), { dateStyle: "medium", timeStyle: "short" });

  const again = () =>
    recheck.mutate(undefined, {
      onSuccess: (r) => {
        if (check.id !== "code_sandbox") notify.saved(t("retryAsked"));
        else if (r.sandbox_starts) notify.saved(t("retryWorked"));
        else notify.warn(t("retryFailed"));
      },
      onError: notify.error,
    });

  return (
    <>
      {off && (
        <>
          <p className="m-0 mt-1 text-xs text-muted">{t("engineSays")}</p>
          <pre className="m-0 max-h-40 overflow-auto rounded-lg border border-line bg-transparent p-2 font-mono text-xs break-words whitespace-pre-wrap select-text">
            {off.why}
          </pre>
          {!!off.left_running && (
            <p className="m-0 text-sm text-muted">{t("leftRunning", { count: off.left_running })}</p>
          )}
          <p className="m-0 text-xs text-muted">
            {off.next_try ? t("nextTry", { time: at(off.next_try) }) : t("noNextTry")}
          </p>
        </>
      )}
      {items && (
        <ul className="m-0 flex list-disc flex-col gap-1 pl-4 text-sm text-muted">
          {items.map((i, n) => (
            <li key={n}>
              {t("checks.given_up.item", {
                what: t(`checks.given_up.kinds.${GIVEN_UP.find((k) => k === i.kind) ?? "other"}`),
                tries: i.tries,
                since: at(i.since),
              })}
              {i.error && <code className="block text-xs break-words">{i.error}</code>}
            </li>
          ))}
        </ul>
      )}
      <div>
        <Explained info={tips("health.retry")}>
          <Button size="compact-xs" variant="default" loading={recheck.isPending} onClick={again}>
            {t("retry")}
          </Button>
        </Explained>
      </div>
    </>
  );
}

/** What an administrator decides about a security check: a choice they made on purpose no longer asks for care. */
function Decision({ check: c }: { check: HealthCheck }) {
  const tips = useTranslations("tips");
  const t = useTranslations("health.accept");
  const format = useFormatter();
  const accept = useAcceptCheck();
  const notify = useNotify();
  const left = c.status === "accepted";
  const at = (c.facts as { accepted_at?: number }).accepted_at;
  return (
    <>
      {left && at && (
        <p className="m-0 text-xs text-muted">
          {t("left", { date: format.dateTime(new Date(at * 1000), { dateStyle: "medium" }) })}
        </p>
      )}
      <Explained info={tips(left ? "health.take" : "health.leave")}>
        <Button
          size="compact-xs"
          variant="subtle"
          loading={accept.isPending}
          onClick={() =>
            accept.mutate(
              { id: c.id, accepted: !left },
              { onSuccess: () => (left ? undefined : notify.saved(t("saved"))), onError: notify.error },
            )
          }
        >
          {t(left ? "take" : "leave")}
        </Button>
      </Explained>
    </>
  );
}

/** Closes at once one's own devices and tokens that nothing uses. */
function CloseIdle() {
  const t = useTranslations("health.checks.own_access");
  const close = useCloseIdleAccess();
  const notify = useNotify();
  const sure = useSure();
  return (
    <Button
      size="compact-xs"
      color="red"
      variant="light"
      loading={close.isPending}
      onClick={() =>
        sure("idleAccess", {}, () =>
          close.mutate(undefined, { onSuccess: () => notify.saved(t("closed")), onError: notify.error }),
        )
      }
    >
      {t("close")}
    </Button>
  );
}

const VIEWS = ["all", "care", "security"] as const;
type View = (typeof VIEWS)[number];

const needsCare = (c: HealthCheck) => c.status === "critical" || c.status === "warning";

/** Each limit that was often reached, and what can be done about it. */
function LimitsMet({ items }: { items: LimitMet[] }) {
  const t = useTranslations();
  const format = useFormatter();
  return (
    <ul className="m-0 flex list-none flex-col gap-3 p-0">
      {items.map((i) => {
        const blocked = blockedOf(i);
        if (!blocked) return null;
        return (
          <li key={i.kind} className="text-sm text-muted">
            {t("health.checks.limits.item", {
              what: t(`blocks.names.${blocked.kind as BlockKind}`),
              times: i.times,
              since: format.dateTime(new Date(i.since * 1000), { dateStyle: "medium", timeStyle: "short" }),
            })}
            <BlockedNote blocked={{ ...blocked, used: blocked.limit }} said className="mt-1" />
          </li>
        );
      })}
    </ul>
  );
}

/** Health center (H-001, W-014): what works, what needs attention and how to fix it. */
export default function HealthPanel() {
  const tips = useTranslations("tips");
  const t = useTranslations("health");
  const tc = useTranslations();
  const format = useFormatter();
  const health = useHealth();
  const admin = useCan("server");
  const diagnostics = useDiagnostics();
  const sure = useSure();
  const rotate = useRotateVaultKeys();
  const openSettings = useUi((s) => s.openSettings);
  const notify = useNotify();
  const words = useFeatureWords();
  const [view, setView] = useState<View>("all");

  const bytes = (n: unknown) => {
    const v = Number(n);
    const gib = v / 2 ** 30;
    return gib >= 1
      ? format.number(gib, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 })
      : format.number(v / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 });
  };

  const values = (c: HealthCheck) => {
    const f = { ...(c.facts as Record<string, string | number | boolean>) };
    for (const k of ["free_bytes", "total_bytes"] as const) if (k in f) f[k] = bytes(f[k]);
    if (c.id === "sensitive_features")
      f.list = format.list(((c.facts as { features?: string[] }).features ?? []).map((id) => words(id).name));
    return f as Record<string, string | number>;
  };

  const download = () =>
    diagnostics.mutate(undefined, {
      onSuccess: (text) => {
        const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
        const a = document.createElement("a");
        a.href = url;
        a.download = "bragnan-diagnostics.json";
        a.click();
        URL.revokeObjectURL(url);
        notify.saved(t("diagnosticsSaved"));
      },
      onError: notify.error,
    });

  if (health.isPending) return <PanelSkeleton />;
  if (health.isError) return <Alert color="red">{errorMessage(health.error, tc)}</Alert>;

  const report = health.data;
  const attention = report.checks.filter(needsCare).length;
  const shown = report.checks.filter((c) => view === "all" || (view === "care" ? needsCare(c) : c.security));

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <p className="m-0 text-[15px] font-semibold" role="status">
            {attention === 0 ? t("allGood") : t("attention", { count: attention })}
          </p>
          <p className="m-0 mt-1 text-xs text-muted">
            {t(report.instance ? "introAdmin" : "introUser")}{" "}
            {t("checkedAt", {
              time: format.dateTime(new Date(report.checked_at), { timeStyle: "short" }),
              version: report.version,
            })}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="xs"
            variant="default"
            leftSection={<IconRefresh size={14} />}
            loading={health.isFetching}
            onClick={() => void health.refetch()}
          >
            {t("refresh")}
          </Button>
          {admin && (
            <Explained info={tips("health.diagnostics")}>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconDownload size={14} />}
                loading={diagnostics.isPending}
                onClick={download}
              >
                {t("diagnostics")}
              </Button>
            </Explained>
          )}
        </div>
      </div>

      <SegmentedControl
        data-views
        className="self-start"
        size="xs"
        aria-label={t("views.label")}
        value={view}
        onChange={(v) => setView(v as View)}
        data={VIEWS.map((value) => ({ value, label: t(`views.${value}`) }))}
      />
      {shown.length === 0 && <p className="m-0 text-sm text-muted">{t("nothingHere")}</p>}

      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("listLabel")}>
        {shown.map((c) => {
          const { icon: StatusIcon, color } = statusIcon[c.status];
          const action = [actions[c.id], otherActions[c.id]].find((a) => a?.when.includes(c.status));
          return (
            <li
              key={c.id}
              data-testid={`health-${c.id}`}
              data-status={c.status}
              className="flex items-start gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <StatusIcon size={20} stroke={1.6} className={`mt-0.5 shrink-0 ${color}`} aria-hidden="true" />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="flex flex-wrap items-baseline gap-x-2">
                  <b className="text-sm">{t(`checks.${c.id}.title`)}</b>
                  <span className="text-xs text-muted">
                    {t(`status.${c.status}`)} · {t(`category.${c.category}`)}
                  </span>
                </div>
                <p className="m-0 text-sm text-muted">
                  {t.rich(`checks.${c.id}.${variant(c)}`, { ...rich, ...values(c) })}
                </p>
                {c.id === "host" && (c.facts as { waits?: boolean }).waits && (
                  <p className="m-0 text-sm text-muted">{t("checks.host.waits")}</p>
                )}
                {admin &&
                  c.status === "warning" &&
                  (c.id === "given_up" || (c.facts as { starts?: boolean }).starts === false) && (
                    <Stopped check={c} />
                  )}
                {admin && c.id === "limits" && c.status === "warning" && (
                  <LimitsMet items={(c.facts as { items: LimitMet[] }).items} />
                )}
                {admin &&
                  c.id === "vault_keys" &&
                  c.status === "warning" &&
                  !(c.facts as { rotating?: boolean }).rotating && (
                    <div>
                      <Explained info={tips("health.vaultKeys")}>
                        <Button
                          size="compact-xs"
                          variant="default"
                          loading={rotate.isPending}
                          onClick={() =>
                            void sure("vaultKeys", {}, () =>
                              rotate.mutate(undefined, { onError: notify.error }),
                            )
                          }
                        >
                          {t("checks.vault_keys.action")}
                        </Button>
                      </Explained>
                    </div>
                  )}
                {(action || c.can_accept) && (
                  <div className="flex flex-wrap items-center gap-2">
                    {action && (
                      <Button
                        size="compact-xs"
                        variant="default"
                        onClick={() => openSettings(action.section)}
                      >
                        {t(`checks.${c.id}.${action.label ?? "action"}`)}
                      </Button>
                    )}
                    {c.id === "own_access" && <CloseIdle />}
                    {admin && c.can_accept && <Decision check={c} />}
                  </div>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {admin && (
        <p className="m-0 flex items-start gap-2 text-xs text-muted">
          <IconCircleDashed size={14} className="mt-0.5 shrink-0" aria-hidden="true" />
          {t("diagnosticsHelp")}
        </p>
      )}
    </div>
  );
}
