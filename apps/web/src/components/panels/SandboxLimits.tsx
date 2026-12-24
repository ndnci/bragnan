"use client";

import { Button, NumberInput } from "@mantine/core";
import { IconAlertTriangle } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { type FormEvent, useState } from "react";
import {
  type InstanceSetting,
  type SandboxFeatures,
  type SandboxLimits as Report,
  useInstanceSettings,
  useSaveInstanceSetting,
} from "@/lib/api";
import { FIELD_NEEDS, kindOf, LIMIT_GROUPS, tooMuch } from "@/lib/sandboxLimits";
import { SubmitButton } from "../Explain";
import { useSizes } from "./localModels/Rating";
import { useNotify } from "./ui";

type Limit = Report["limits"][number];

/** How much the sandbox takes of this server: empty follows it, and what it recommends is always shown (ADR-0133). */
export function SandboxLimits({ report, features }: { report: Report; features: SandboxFeatures }) {
  const groups = useInstanceSettings().data?.groups ?? [];
  const units = groups.flatMap((g) => (g.by_host ? [] : g.settings));
  const shown = LIMIT_GROUPS.filter((g) => !g.needs || features[g.needs]).flatMap(
    (g) => units.find((u) => u.id === g.unit) ?? [],
  );
  // A role that does not set the server, or a host that keeps its limits to itself.
  if (shown.length === 0) return null;
  // Saved values are a new form.
  const saved = shown.map((u) => u.fields.map((f) => f.value ?? "").join()).join("|");
  return <Form key={saved} report={report} features={features} units={shown} />;
}

function Form({
  report,
  features,
  units,
}: {
  report: Report;
  features: SandboxFeatures;
  units: InstanceSetting[];
}) {
  const t = useTranslations("settings.sandbox.limits");
  const names = useTranslations("options.units");
  const common = useTranslations("common");
  const format = useFormatter();
  const { bytes } = useSizes();
  const notify = useNotify();
  const save = useSaveInstanceSetting();
  const [saving, setSaving] = useState(false);
  const start = Object.fromEntries(units.flatMap((u) => u.fields.map((f) => [f.name, f.value ?? ""])));
  const [draft, setDraft] = useState<Record<string, string>>(start);

  const limits = new Map(report.limits.map((l) => [l.key, l]));
  const said = (key: string, value: number) =>
    kindOf(key) === "memory"
      ? bytes(value * 2 ** 20)
      : kindOf(key) === "processors"
        ? t("processors", { count: value })
        : format.number(value);
  const applies = (l: Limit) =>
    l.source === "environment" ? l.value : Number(draft[l.key] || Number.NaN) || l.recommended;
  const over = tooMuch(
    Object.fromEntries(report.limits.map((l) => [l.key, applies(l)])),
    Object.fromEntries(report.limits.map((l) => [l.key, l.recommended])),
    report.memory_mb,
  );
  const changed = units.filter((u) => u.fields.some((f) => draft[f.name] !== start[f.name]));
  const chosen = units.some((u) => u.fields.some((f) => draft[f.name]));

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      for (const unit of changed)
        await save.mutateAsync({
          unit: unit.id,
          values: Object.fromEntries(unit.fields.map((f) => [f.name, draft[f.name] || null])),
        });
      notify.saved();
    } catch (error) {
      notify.error(error);
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      className="flex flex-col gap-4 border-t border-line pt-3"
      aria-labelledby="sandbox-limits"
      onSubmit={(e) => void submit(e)}
    >
      <div className="flex flex-col gap-1">
        <h3 id="sandbox-limits" className="m-0 text-sm font-semibold text-ink">
          {t("title")}
        </h3>
        <p className="m-0 text-xs text-muted">
          {t("intro", {
            memory: bytes(report.memory_mb * 2 ** 20),
            processors: t("processors", { count: report.cpus }),
          })}
        </p>
      </div>
      {units.map((unit) => (
        <fieldset key={unit.id} className="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
          <legend className="mb-2 p-0 text-[13px] font-semibold text-ink">{names(`${unit.id}.name`)}</legend>
          {/* Beside each other, two fields share their lines: a name and an explanation of one line or two. */}
          <div className="grid gap-x-4 sm:grid-cols-2">
            {unit.fields.map((f) => {
              const limit = limits.get(f.name);
              const needs = FIELD_NEEDS[f.name];
              if (!limit || (needs && !features[needs])) return null;
              const fixed = limit.source === "environment";
              const kind = kindOf(f.name);
              return (
                <div key={f.name} className="row-span-5 grid min-w-0 grid-rows-subgrid pb-3">
                  <NumberInput
                    size="xs"
                    className="row-span-3 grid grid-rows-subgrid"
                    label={names(`${unit.id}.${f.name}`)}
                    description={names(`${unit.id}.${f.name}Hint`)}
                    placeholder={t("auto", { value: said(f.name, limit.recommended) })}
                    disabled={fixed}
                    data-reason-shown
                    allowDecimal={kind === "processors"}
                    allowNegative={false}
                    decimalScale={1}
                    step={kind === "processors" ? 0.5 : kind === "memory" ? 256 : 1}
                    min={limit.min}
                    max={limit.max}
                    suffix={kind === "memory" ? " MB" : undefined}
                    thousandSeparator=" "
                    value={fixed ? limit.value : draft[f.name] ? Number(draft[f.name]) : ""}
                    onChange={(v) => setDraft((d) => ({ ...d, [f.name]: v === "" ? "" : String(v) }))}
                  />
                  <small className="mt-1 text-xs text-muted">
                    {fixed
                      ? t("fixed")
                      : t("recommended", {
                          value: said(f.name, limit.recommended),
                          min: said(f.name, limit.min),
                          max: said(f.name, limit.max),
                        })}
                  </small>
                  {over.includes(f.name) && (
                    <small role="status" className="mt-1 flex items-start gap-1 text-xs text-warn">
                      <IconAlertTriangle size={14} className="mt-px shrink-0" aria-hidden="true" />
                      {t("tooMuch")}
                    </small>
                  )}
                </div>
              );
            })}
          </div>
        </fieldset>
      ))}
      <div className="flex flex-wrap gap-2">
        <SubmitButton
          size="xs"
          loading={saving}
          disabled={changed.length === 0}
          reason={common("nothingChanged")}
        >
          {t("save")}
        </SubmitButton>
        {chosen && (
          <Button
            size="xs"
            variant="default"
            disabled={saving}
            onClick={() => setDraft((d) => Object.fromEntries(Object.keys(d).map((k) => [k, ""])))}
          >
            {t("allAuto")}
          </Button>
        )}
      </div>
    </form>
  );
}
