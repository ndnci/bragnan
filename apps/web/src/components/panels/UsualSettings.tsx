"use client";

import { Button, Switch } from "@mantine/core";
import { IconPencil } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { formatMoney } from "@bragnan/client/money";
import { asUsual, formatMinutes, withOption, type RequestOptions } from "@bragnan/client/requestLimits";
import { offersThinking, THINKING, type Thinking } from "@bragnan/client/thinking";
import { useCan, useOffered } from "@/lib/access";
import { useModelChoice } from "@/lib/api";
import { useUsual } from "@/lib/usual";
import { DisabledReason } from "../Explain";
import { FormModal } from "../FormModal";
import { Notice } from "../Notice";
import { RequestLimitsForm, useCurrency } from "../run/RequestLimits";
import { Select } from "../Select";
import { Card } from "./ui";

/** What every new request is given, so that nobody ticks the same options each time (ADR-0269). */
export function UsualSettings() {
  const t = useTranslations("usual");
  const tc = useTranslations("composer");
  const tk = useTranslations("thinking");
  const tv = useTranslations("selfCheck");
  const ta = useTranslations("acceptAll");
  const tf = useTranslations("fast");
  const format = useFormatter();
  const currency = useCurrency();
  const choice = useModelChoice(null).data;
  const mayResearch = useCan("deep_research");
  const checks = useOffered("self_check");
  const mayAccept = useOffered("accept_all");
  const mayHurry = useOffered("fast");
  const [usual, keep] = useUsual();
  const [editing, setEditing] = useState(false);
  const set = (change: Partial<RequestOptions>) => keep(asUsual(withOption(usual, change)));
  const thinks = offersThinking(choice) && choice?.thinking?.allowed !== false;
  const limits = [
    usual.budgetMicros !== null && currency && formatMoney(format, usual.budgetMicros, currency),
    usual.minutes !== null && formatMinutes(format, usual.minutes),
  ].filter(Boolean);
  return (
    <Card id="usual" title={t("title")} intro={t("about")}>
      <div className="flex max-w-xl flex-col gap-4">
        <DisabledReason className="block" reason={thinks ? null : tk("off.instance")}>
          <Select
            label={t("thinking")}
            disabled={!thinks}
            description={thinks ? undefined : tk("off.instance")}
            value={usual.thinking ?? "auto"}
            onChange={(v) => v !== null && set({ thinking: v === "auto" ? null : (v as Thinking) })}
            allowDeselect={false}
            data={(["auto", ...THINKING] as const).map((how) => ({
              value: how,
              label: tk(`${how}.name`),
              hint: tk(`${how}.about`),
            }))}
          />
        </DisabledReason>
        <DisabledReason className="block" reason={mayResearch ? null : tc("researchOff")}>
          <Switch
            label={t("research")}
            description={mayResearch ? tc("researchHint") : tc("researchOff")}
            disabled={!mayResearch}
            checked={usual.research}
            onChange={(e) => set({ research: e.currentTarget.checked })}
          />
        </DisabledReason>
        {usual.research && <Notice tone="warn">{t("researchCost")}</Notice>}
        {checks && (
          <Switch
            label={t("check")}
            description={tv("hint")}
            checked={usual.check}
            onChange={(e) => set({ check: e.currentTarget.checked })}
          />
        )}
        {mayHurry && (
          <Switch
            label={t("fast")}
            description={tf("hint")}
            checked={usual.fast}
            onChange={(e) => set({ fast: e.currentTarget.checked })}
          />
        )}
        {mayAccept && (
          <Switch
            label={t("accept")}
            description={ta("usual")}
            checked={usual.acceptAll}
            onChange={(e) => set({ acceptAll: e.currentTarget.checked })}
          />
        )}
        {mayAccept && usual.acceptAll && <Notice tone="warn">{ta("usualCare")}</Notice>}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="flex min-w-0 flex-col text-sm">
            <span>{t("limits")}</span>
            <span className="text-xs text-muted">
              {limits.length > 0 ? limits.join(" · ") : t("noLimits")}
            </span>
          </span>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconPencil size={14} aria-hidden="true" />}
            aria-label={t("changeLimits")}
            onClick={() => setEditing(true)}
          >
            {t("change")}
          </Button>
        </div>
      </div>
      <FormModal opened={editing} onClose={() => setEditing(false)} title={t("limitsTitle")} size="md">
        <RequestLimitsForm
          title={t("limitsTitle")}
          help={t("limitsHelp")}
          initial={usual}
          onCancel={() => setEditing(false)}
          onSubmit={(l) => {
            set(l);
            setEditing(false);
          }}
        />
      </FormModal>
    </Card>
  );
}
