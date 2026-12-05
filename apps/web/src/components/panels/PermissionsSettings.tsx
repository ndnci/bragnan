"use client";

import { Badge, Loader, SegmentedControl, Switch } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconAlertOctagon } from "@tabler/icons-react";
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
      <section
        className={`rounded-2xl border p-4 ${tools.data.halted ? "border-danger bg-danger/5" : "border-line bg-bg"}`}
      >
        <div className="flex items-start gap-3">
          <IconAlertOctagon size={22} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
          <div className="flex-1">
            <h3 className="m-0 text-[15px] font-semibold">{t("killTitle")}</h3>
            <p className="m-0 mt-1 text-xs text-muted">{t("killHelp")}</p>
          </div>
          <Switch
            color="red"
            checked={tools.data.halted}
            disabled={haltAgent.isPending}
            onChange={(e) => haltAgent.mutate(e.currentTarget.checked, { onError })}
            aria-label={t("killTitle")}
            label={tools.data.halted ? t("stopped") : t("active")}
            labelPosition="left"
          />
        </div>
        {tools.data.instance_halted && (
          <p role="status" className="m-0 mt-2 text-xs text-danger">
            {t("instanceHaltedNotice")}
          </p>
        )}
      </section>

      {me?.user.is_instance_admin && (
        <section className="rounded-2xl border border-line bg-bg p-4">
          <div className="flex items-start gap-3">
            <div className="flex-1">
              <h3 className="m-0 text-[15px] font-semibold">{t("instanceTitle")}</h3>
              <p className="m-0 mt-1 text-xs text-muted">{t("instanceHelp")}</p>
            </div>
            <Switch
              color="red"
              checked={tools.data.instance_halted}
              disabled={haltInstance.isPending}
              onChange={(e) => haltInstance.mutate(e.currentTarget.checked, { onError })}
              aria-label={t("instanceTitle")}
            />
          </div>
        </section>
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

function riskColor(risk: string) {
  return risk === "critical" ? "red" : risk === "sensitive" ? "yellow" : "teal";
}
