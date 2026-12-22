"use client";

import { Button, SegmentedControl, Switch } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconAlertOctagon } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useRevokeToolGrant, useSetHalted, useSetToolPolicy, useTools, type ToolGrant } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { InfoBadge } from "../Explain";
import { PanelSkeleton } from "./ui";
import { useToolText, useToolTitle } from "@/lib/tools";

type Choice = "default" | "allow" | "ask" | "deny";

/**
 * What the agent may do on its own. Rules are the user's alone: the agent has no tool that can
 * change them. Critical actions always ask, whatever the rule.
 */
export function PermissionsSettings() {
  const t = useTranslations("settings.permissions");
  const tr = useTranslations("run.approval");
  const tc = useTranslations();
  const format = useFormatter();
  const tools = useTools();
  const title = useToolTitle();
  const details = useToolText("details");
  const setPolicy = useSetToolPolicy();
  const haltAgent = useSetHalted("agent");

  if (!tools.data) return <PanelSkeleton />;
  const onError = (e: unknown) =>
    notifications.show({
      message: errorMessage(e, tc),
      color: "red",
      closeButtonProps: { "aria-label": tc("common.close") },
    });

  return (
    <div className="grid gap-3">
      <KillSwitch
        icon={<IconAlertOctagon size={22} aria-hidden="true" />}
        title={t("killTitle")}
        help={t("killHelp")}
        on={tools.data.halted}
        busy={haltAgent.isPending}
        onLabel={t("stopped")}
        offLabel={t("active")}
        onChange={(v) => haltAgent.mutate(v, { onError })}
        notice={tools.data.instance_halted ? t("instanceHaltedNotice") : null}
      />

      {tools.data.grants.length > 0 && <Grants grants={tools.data.grants} onError={onError} />}

      <section className="rounded-2xl border border-line bg-bg p-4">
        <h3 className="m-0 text-[15px] font-semibold">{t("toolsTitle")}</h3>
        <p className="m-0 mt-1 text-xs text-muted">{t(tools.data.free ? "toolsHelpFree" : "toolsHelp")}</p>
        <ul className="m-0 mt-3 list-none divide-y divide-line p-0">
          {tools.data.tools.map((tool) => {
            const value: Choice = (tool.rule as Choice | null) ?? "default";
            return (
              <li key={tool.name} className="py-3" data-testid={`tool-${tool.name}`}>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium">{title(tool.name, tool.title)}</span>
                  <InfoBadge
                    info={
                      // Free here, it does not ask as its risk would have it.
                      tools.data.free && tool.effective === "allow" && tool.risk !== "low" && !tool.rule
                        ? t("freeNote")
                        : tr(`riskInfo.${tool.risk}`)
                    }
                    size="xs"
                    variant="light"
                    color={riskColor(tool.risk)}
                  >
                    {t(`risk.${tool.risk}`)}
                  </InfoBadge>
                  <InfoBadge info={t(`effectInfo.${tool.effect}`)} size="xs" variant="outline" color="gray">
                    {t(`effect.${tool.effect}`)}
                  </InfoBadge>
                  <span className="ms-auto text-[11px] text-muted">
                    {t("effective", { decision: t(`decision.${tool.effective}`) })}
                  </span>
                </div>
                <p className="m-0 mt-1 text-xs text-muted [overflow-wrap:anywhere]">
                  {details(tool.name, tool.description)}
                </p>
                <SegmentedControl
                  mt="xs"
                  size="xs"
                  value={value}
                  disabled={setPolicy.isPending}
                  aria-label={t("ruleFor", { tool: title(tool.name, tool.title) })}
                  onChange={(v) =>
                    setPolicy.mutate(
                      { name: tool.name, decision: v === "default" ? null : (v as "allow" | "ask" | "deny") },
                      { onError },
                    )
                  }
                  data={[
                    { value: "default", label: t("rule.default") },
                    { value: "allow", label: t("rule.allow"), disabled: !tool.can_allow },
                    { value: "ask", label: t("rule.ask") },
                    { value: "deny", label: t("rule.deny") },
                  ]}
                />
                {!tool.can_allow && (
                  <p className="m-0 mt-1 text-[11px] text-muted">
                    {t(tool.effective === "allow" ? "freeNote" : "criticalNote")}
                  </p>
                )}
                {tool.rule_origin === "approval" && (
                  <p className="m-0 mt-1 text-[11px] text-muted">
                    {tool.rule_expires_at
                      ? t("rememberedUntil", {
                          date: format.dateTime(new Date(tool.rule_expires_at), {
                            dateStyle: "medium",
                            timeStyle: "short",
                          }),
                        })
                      : t("remembered")}
                  </p>
                )}
              </li>
            );
          })}
        </ul>
      </section>
    </div>
  );
}

/** What the person allowed by answering for longer than one request: each can be taken back. */
function Grants({ grants, onError }: { grants: readonly ToolGrant[]; onError: (e: unknown) => void }) {
  const t = useTranslations("settings.permissions.grants");
  const format = useFormatter();
  const title = useToolTitle();
  const revoke = useRevokeToolGrant();
  return (
    <section className="rounded-2xl border border-line bg-bg p-4" data-testid="tool-grants">
      <h3 className="m-0 text-[15px] font-semibold">{t("title")}</h3>
      <p className="m-0 mt-1 text-xs text-muted">{t("help")}</p>
      <ul className="m-0 mt-3 list-none divide-y divide-line p-0">
        {grants.map((g) => {
          const name = g.kind === "addresses" ? t("addresses") : title(g.tool ?? "", g.title ?? "");
          return (
            <li key={g.id} className="flex flex-wrap items-center gap-2 py-2.5">
              <div className="min-w-0 flex-1">
                <p className="m-0 text-sm font-medium">{name}</p>
                <p className="m-0 text-[11px] text-muted">
                  {g.expires_at
                    ? t("until", {
                        date: format.dateTime(new Date(g.expires_at), {
                          dateStyle: "medium",
                          timeStyle: "short",
                        }),
                      })
                    : t("always")}
                </p>
              </div>
              <Button
                size="compact-sm"
                variant="default"
                aria-label={t("takeBackOf", { action: name })}
                loading={revoke.isPending && revoke.variables === g.id}
                onClick={() => revoke.mutate(g.id, { onError })}
              >
                {t("takeBack")}
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

export function KillSwitch(props: {
  icon: React.ReactNode;
  title: string;
  help: string;
  on: boolean;
  busy: boolean;
  onLabel: string;
  offLabel: string;
  onChange: (on: boolean) => void;
  notice: string | null;
}) {
  return (
    <section
      className={`flex items-start gap-3 rounded-2xl border p-4 ${props.on ? "border-danger bg-danger/5" : "border-line bg-bg"}`}
    >
      <span className="mt-0.5 shrink-0 text-danger">{props.icon}</span>
      <div className="min-w-0 flex-1">
        <h3 className="m-0 text-[15px] font-semibold">{props.title}</h3>
        <p className="m-0 mt-1 text-xs text-muted">{props.help}</p>
        {props.notice && (
          <p role="status" className="m-0 mt-2 text-xs text-danger">
            {props.notice}
          </p>
        )}
      </div>
      <Switch
        className="shrink-0"
        color="red"
        checked={props.on}
        disabled={props.busy}
        onChange={(e) => props.onChange(e.currentTarget.checked)}
        aria-label={props.title}
        label={props.on ? props.onLabel : props.offLabel}
        labelPosition="left"
      />
    </section>
  );
}

function riskColor(risk: string) {
  return risk === "critical" ? "red" : risk === "sensitive" ? "yellow" : "teal";
}
