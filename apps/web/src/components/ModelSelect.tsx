"use client";

import type { Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import { useModelEnds } from "@/lib/modelEnds";
import { modelGroups, type ListedUse } from "@/lib/modelUses";
import type { OptionData } from "@/lib/options";
import { Select, type SelectProps } from "./Select";

/**
 * The models a provider listed: those made for this use first, then its others, since some
 * providers do not say what a model is for. Only a provider without a list leaves a name to type.
 */
export function ModelSelect({
  provider,
  use,
  usual,
  value,
  onChange,
  description,
  ...props
}: Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect" | "clearable" | "creatable"> & {
  provider: Schemas["ProviderDto"] | undefined;
  /** What the model is for; every model of the provider when absent. */
  use?: ListedUse;
  /** What an empty choice means, when it may stay empty. */
  usual?: string;
  value: string;
  onChange: (model: string) => void;
}) {
  const t = useTranslations("settings.modelList");
  const ends = useModelEnds();
  const { fit, others } = useMemo(() => modelGroups(provider, use), [provider, use]);
  const none = !!provider && fit.length + others.length === 0;
  const data: OptionData = useMemo(() => {
    const listed = new Map((provider?.models ?? []).map((m) => [m.id, m.ends]));
    const option = (id: string) => ({ value: id, label: id, hint: ends(listed.get(id))?.text });
    const known = fit.includes(value) || others.includes(value);
    const own = value && !known ? [option(value)] : [];
    const first = usual ? [{ value: "", label: usual, always: true }] : [];
    if (!use || !fit.length || !others.length) return [...first, ...own, ...[...fit, ...others].map(option)];
    return [
      ...first,
      ...own,
      { group: t("fit"), items: fit.map(option) },
      { group: t("others"), items: others.map(option) },
    ];
  }, [fit, others, value, usual, use, t, provider, ends]);
  return (
    <Select
      {...props}
      description={none ? t("none") : description}
      placeholder={props.placeholder ?? (provider ? t("pick") : t("providerFirst"))}
      data={data}
      value={value || (usual ? "" : null)}
      allowDeselect={false}
      creatable={none}
      onChange={(v) => onChange(v ?? "")}
    />
  );
}
