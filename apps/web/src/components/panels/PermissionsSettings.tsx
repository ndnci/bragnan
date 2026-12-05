"use client";

import { Badge, Loader, SegmentedControl, Switch } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconAlertOctagon, IconServer2 } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useMe, useSetHalted, useSetToolPolicy, useTools } from "@/lib/api";
import { errorMessage } from "@/lib/errors";

type Choice = "default" | "allow" | "ask" | "deny";

/**
 * What the agent may do on its own. Rules are the user's alone: the agent has no tool that can
 * change them. Critical actions always ask, whatever the rule.
 */
export function PermissionsSettings() {
  const t = useTranslations("settings.permissions");
  const tc = useTranslations();
  const format = useFormatter();
  const { data: me } = useMe();
  const tools = useTools();
  const setPolicy = useSetToolPolicy();
  const haltAgent = useSetHalted("agent");
  const haltInstance = useSetHalted("instance");

  if (!tools.data) return <Loader size="sm" />;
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
      {me?.user.is_instance_admin && (
        <KillSwitch
          icon={<IconServer2 size={22} aria-hidden="true" />}
          title={t("instanceTitle")}
          help={t("instanceHelp")}
          on={tools.data.instance_halted}
          busy={haltInstance.isPending}
          onLabel={t("instancePaused")}
          offLabel={t("active")}
          onChange={(v) => haltInstance.mutate(v, { onError })}
          notice={null}
        />
      )}

      <section className="rounded-2xl border border-line bg-bg p-4">
        <h3 className="m-0 text-[15px] font-semibold">{t("toolsTitle")}</h3>
        <p className="m-0 mt-1 text-xs text-muted">{t("toolsHelp")}</p>
        <ul className="m-0 mt-3 list-none divide-y divide-line p-0">
          {tools.data.tools.map((tool) => {
            const value: Choice = (tool.rule as Choice | null) ?? "default";
            return (
              <li key={tool.name} className="py-3" data-testid={`tool-${tool.name}`}>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium">{tool.title}</span>
                  <Badge size="xs" variant="light" color={riskColor(tool.risk)}>
                    {t(`risk.${tool.risk}`)}
                  </Badge>
                  <Badge size="xs" variant="outline" color="gray">
                    {t(`effect.${tool.effect}`)}
                  </Badge>
                  <span className="ml-auto text-[11px] text-muted">
                    {t("effective", { decision: t(`decision.${tool.effective}`) })}
                  </span>
                </div>
                <p className="m-0 mt-1 text-xs text-muted">{tool.description}</p>
                <SegmentedControl
                  mt="xs"
                  size="xs"
                  value={value}
                  disabled={setPolicy.isPending}
                  aria-label={t("ruleFor", { tool: tool.title })}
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
                {!tool.can_allow && <p className="m-0 mt-1 text-[11px] text-muted">{t("criticalNote")}</p>}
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

function KillSwitch(props: {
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
