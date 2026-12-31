"use client";

import { useTranslations } from "next-intl";
import { Notice } from "@/components/Notice";
import { useLocalVoice, useProviderName, useProviders, type InstanceSetting } from "@/lib/api";

/** What writes down what people say now, with its model, and what keeps it from doing so. */
export function DictationNow({ setting }: { setting: InstanceSetting }) {
  const t = useTranslations("options.units.dictation");
  const te = useTranslations("voice.everyone");
  const local = useLocalVoice();
  const providers = useProviders();
  const nameOf = useProviderName();
  const value = (name: string) => setting.fields.find((f) => f.name === name)?.value ?? "";
  const by = value("by") || "device";
  const model = value("model");
  const models = local.data?.status?.models.filter((m) => m.kind === "stt") ?? [];
  const provider = providers.data?.find((p) => p.id === value("provider"));
  const said =
    by === "server"
      ? [t("by_server"), models.find((m) => m.id === model)?.name ?? model]
      : by === "provider"
        ? [provider ? nameOf(provider) : t("by_provider"), model]
        : [t("by_device")];
  const trouble =
    by === "server" && local.data && !local.data.configured
      ? "serviceMissing"
      : by === "server" && local.data?.status && !models.some((m) => m.installed)
        ? "serverMissing"
        : by === "provider" && providers.data && !(provider?.shared && provider.enabled)
          ? "providerGone"
          : null;
  return (
    <>
      <small className="mt-1 block text-xs text-ink">{said.filter(Boolean).join(" · ")}</small>
      {trouble && (
        <div className="mt-2">
          <Notice tone="warn">{te(trouble)}</Notice>
        </div>
      )}
    </>
  );
}
