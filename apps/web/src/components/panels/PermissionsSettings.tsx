"use client";

import { Accordion, Button, SegmentedControl, Switch, TextInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconAlertOctagon, IconSearch } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Notice } from "@/components/Notice";
import { useRevokeToolGrant, useSetHalted, useSetToolPolicy, useTools, type ToolGrant } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { fold } from "@bragnan/client/table";
import { InfoBadge, Explained } from "../Explain";
import { Select } from "../Select";
import { PanelSkeleton } from "./ui";
import { bySubject, useToolText, useToolTitle } from "@/lib/tools";
import { MyChecks } from "./OwnChecks";
import { SecondOpinionSettings } from "./SecondOpinionSettings";
import { useSure } from "@/lib/useSure";

type Tool = NonNullable<ReturnType<typeof useTools>["data"]>["tools"][number];

const RISKS = ["low", "sensitive", "critical"] as const;
/** What happens now, or only what the person changed. */
const NOW = ["allow", "ask", "deny", "yours"] as const;

type Choice = "default" | "allow" | "ask" | "deny";

/**
 * What the agent may do on its own. Rules are the user's alone: the agent has no tool that can
 * change them. Critical actions always ask, whatever the rule.
 */
export function PermissionsSettings() {
  const t = useTranslations("settings.permissions");
  const tc = useTranslations();
  const tools = useTools();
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

      <SecondOpinionSettings />

      <MyChecks />

      <ToolRules tools={tools.data.tools} free={tools.data.free} onError={onError} />
    </div>
  );
}

/**
 * Every action by subject, folded: a person looks for one by its words, or narrows the list to a subject, a
 * risk or what happens now. What is looked for is shown unfolded.
 */
function ToolRules({
  tools,
  free,
  onError,
}: {
  tools: readonly Tool[];
  free: boolean;
  onError: (e: unknown) => void;
}) {
  const t = useTranslations("settings.permissions");
  const tr = useTranslations("run.approval");
  const group = useTranslations("tools.groups");
  const title = useToolTitle();
  const details = useToolText("details");
  const [words, setWords] = useState("");
  const [subject, setSubject] = useState<string | null>(null);
  const [risk, setRisk] = useState<string | null>(null);
  const [now, setNow] = useState<string | null>(null);
  const [opened, setOpened] = useState<string[]>([]);
  const looked = fold(words.trim()).split(/\s+/).filter(Boolean);
  const narrowed = looked.length > 0 || !!subject || !!risk || !!now;

  const all = bySubject(tools);
  const found = all
    .filter((g) => !subject || g.subject === subject)
    .map((g) => ({
      ...g,
      tools: g.tools.filter((x) => {
        if (risk && x.risk !== risk) return false;
        if (now === "yours" ? !x.rule : now && x.effective !== now) return false;
        const text = fold(
          `${title(x.name, x.title)} ${details(x.name, x.description)} ${group(g.subject)} ${x.name}`,
        );
        return looked.every((w) => text.includes(w));
      }),
    }))
    .filter((g) => g.tools.length > 0);
  const count = found.reduce((n, g) => n + g.tools.length, 0);
  const clear = () => {
    setWords("");
    setSubject(null);
    setRisk(null);
    setNow(null);
  };

  return (
    <section className="rounded-2xl border border-line bg-bg p-4">
      <h3 className="m-0 text-[15px] font-semibold">{t("toolsTitle")}</h3>
      <p className="m-0 mt-1 text-xs text-muted">{t(free ? "toolsHelpFree" : "toolsHelp")}</p>
      <div className="mt-3 grid gap-2 sm:grid-cols-3">
        <TextInput
          className="sm:col-span-3"
          label={t("find.words")}
          placeholder={t("find.example")}
          leftSection={<IconSearch size={15} aria-hidden="true" />}
          maxLength={100}
          value={words}
          onChange={(e) => setWords(e.currentTarget.value)}
        />
        <Select
          label={t("find.subject")}
          placeholder={t("find.any")}
          clearable
          data={all.map((g) => ({
            value: g.subject,
            label: group(g.subject),
            hint: t("find.count", { count: g.tools.length }),
          }))}
          value={subject}
          onChange={setSubject}
        />
        <Select
          label={t("find.risk")}
          placeholder={t("find.any")}
          clearable
          data={RISKS.map((r) => ({ value: r, label: t(`risk.${r}`), hint: tr(`riskInfo.${r}`) }))}
          value={risk}
          onChange={setRisk}
        />
        <Select
          label={t("find.now")}
          placeholder={t("find.any")}
          clearable
          data={NOW.map((d) => ({ value: d, label: t(`find.${d}`) }))}
          value={now}
          onChange={setNow}
        />
      </div>
      <div className="mt-2 flex min-h-7 items-center justify-between gap-2 text-xs text-muted">
        <span role="status">{t("find.count", { count })}</span>
        {narrowed && (
          <Button size="compact-xs" variant="subtle" onClick={clear}>
            {t("find.clear")}
          </Button>
        )}
      </div>
      {found.length === 0 ? (
        <p className="m-0 mt-2 text-sm text-muted">{t("find.none")}</p>
      ) : (
        <Accordion
          multiple
          className="mt-1"
          variant="separated"
          radius="md"
          // Looking for something: what was found is in sight, whatever was folded before.
          value={narrowed ? found.map((g) => g.subject) : opened}
          onChange={(v) => !narrowed && setOpened(v)}
        >
          {found.map((g) => {
            const yours = g.tools.filter((x) => x.rule).length;
            return (
              <Accordion.Item key={g.subject} value={g.subject} data-testid={`tools-${g.subject}`}>
                <Accordion.Control>
                  <span className="flex flex-wrap items-baseline gap-x-2">
                    <span className="text-sm font-medium">{group(g.subject)}</span>
                    <span className="text-xs text-muted">
                      {t("find.count", { count: g.tools.length })}
                      {yours > 0 && ` · ${t("find.yoursCount", { count: yours })}`}
                    </span>
                  </span>
                </Accordion.Control>
                <Accordion.Panel>
                  <ul className="m-0 list-none divide-y divide-line p-0">
                    {g.tools.map((tool) => (
                      <ToolRule key={tool.name} tool={tool} free={free} onError={onError} />
                    ))}
                  </ul>
                </Accordion.Panel>
              </Accordion.Item>
            );
          })}
        </Accordion>
      )}
    </section>
  );
}

function ToolRule({ tool, free, onError }: { tool: Tool; free: boolean; onError: (e: unknown) => void }) {
  const t = useTranslations("settings.permissions");
  const tr = useTranslations("run.approval");
  const format = useFormatter();
  const title = useToolTitle();
  const details = useToolText("details");
  const setPolicy = useSetToolPolicy();
  const value: Choice = (tool.rule as Choice | null) ?? "default";
  return (
    <li className="py-3" data-testid={`tool-${tool.name}`}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm font-medium">{title(tool.name, tool.title)}</span>
        <InfoBadge
          info={
            // Free here, it does not ask as its risk would have it.
            free && tool.effective === "allow" && tool.risk !== "low" && !tool.rule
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
}

/** What the person allowed by answering for longer than one request: each can be taken back. */
function Grants({ grants, onError }: { grants: readonly ToolGrant[]; onError: (e: unknown) => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.permissions.grants");
  const format = useFormatter();
  const title = useToolTitle();
  const sure = useSure();
  const revoke = useRevokeToolGrant();
  return (
    <section className="rounded-2xl border border-line bg-bg p-4" data-testid="tool-grants">
      <h3 className="m-0 text-[15px] font-semibold">{t("title")}</h3>
      <p className="m-0 mt-1 text-xs text-muted">{t("help")}</p>
      <ul className="m-0 mt-3 list-none divide-y divide-line p-0">
        {grants.map((g) => {
          const name =
            g.kind === "addresses"
              ? t("addresses")
              : g.kind === "service"
                ? t("service", { service: g.title ?? "" })
                : g.kind === "everything"
                  ? t("everything")
                  : g.kind === "doubt"
                    ? t("noDoubt", { action: title(g.tool ?? "", g.title ?? "") })
                    : title(g.tool ?? "", g.title ?? "");
          return (
            <li key={g.id} className="flex flex-wrap items-center gap-2 py-2.5">
              <div className="words">
                <p className="m-0 text-sm font-medium">{name}</p>
                <p className="m-0 text-[11px] text-muted">
                  {g.expires_at
                    ? t("until", {
                        date: format.dateTime(new Date(g.expires_at), {
                          dateStyle: "medium",
                          timeStyle: "short",
                        }),
                      })
                    : g.automation
                      ? t("inAutomation", { name: g.automation })
                      : g.automations
                        ? t("inAutomations")
                        : t("always")}
                </p>
              </div>
              <Explained info={tips("takeBack")}>
                <Button
                  size="compact-sm"
                  variant="default"
                  aria-label={t("takeBackOf", { action: name })}
                  data-info={tips("takeBack")}
                  loading={revoke.isPending && revoke.variables === g.id}
                  onClick={() =>
                    void sure("permission", { action: name }, () => revoke.mutate(g.id, { onError }))
                  }
                >
                  {t("takeBack")}
                </Button>
              </Explained>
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
      className={`flex flex-wrap items-start gap-3 rounded-2xl border p-4 ${props.on ? "border-danger bg-danger/5" : "border-line bg-bg"}`}
    >
      <span className="mt-0.5 shrink-0 text-danger">{props.icon}</span>
      <div className="words">
        <h3 className="m-0 text-[15px] font-semibold">{props.title}</h3>
        <p className="m-0 mt-1 text-xs text-muted">{props.help}</p>
        {props.notice && (
          <Notice role="status" className="mt-2">
            {props.notice}
          </Notice>
        )}
      </div>
      <Switch
        className="ms-auto shrink-0"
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
