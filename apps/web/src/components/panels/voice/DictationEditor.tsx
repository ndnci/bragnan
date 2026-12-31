"use client";

import { Radio } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { hasVoice } from "@bragnan/client/providers";
import { Alert } from "@/components/Alert";
import { SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { ModelSelect } from "@/components/ModelSelect";
import { Notice } from "@/components/Notice";
import { ProviderMark } from "@/components/ProviderMark";
import { Select } from "@/components/Select";
import {
  useLocalVoice,
  useProviderCatalog,
  useProviderName,
  useProviders,
  useSaveInstanceSetting,
  type InstanceSetting,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import type { OptionEditorProps } from "@/lib/optionEditors";
import { useNotify } from "../ui";

const valueOf = (s: InstanceSetting, name: string) => s.fields.find((f) => f.name === name)?.value ?? "";

/** The providers shared with everyone that write speech down. */
export function useSharedEars() {
  const providers = useProviders();
  const catalog = useProviderCatalog();
  return (providers.data ?? []).filter((p) => p.shared && p.enabled && hasVoice(p, catalog.data));
}

/** What writes down what people say, for everyone who chose nothing else (ADR-0287). */
export default function DictationEditor({ setting, opened, onSaved, onClose }: OptionEditorProps) {
  const t = useTranslations("options.units.dictation");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("name")} guarded>
      <Form setting={setting} onSaved={onSaved} onClose={onClose} />
    </FormModal>
  );
}

function Form({ setting, onSaved, onClose }: Pick<OptionEditorProps, "setting" | "onSaved" | "onClose">) {
  const t = useTranslations("voice.everyone");
  const to = useTranslations("options.units.dictation");
  const tv = useTranslations("voice");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useSaveInstanceSetting();
  const local = useLocalVoice();
  const providerName = useProviderName();
  const shared = useSharedEars();
  const [by, setBy] = useState(valueOf(setting, "by") || "device");
  const [providerId, setProviderId] = useState(valueOf(setting, "provider") || null);
  const [model, setModel] = useState(valueOf(setting, "model"));

  const installed = (local.data?.status?.models ?? []).filter((m) => m.kind === "stt" && m.installed);
  const provider = shared.find((p) => p.id === providerId) ?? (shared.length === 1 ? shared[0] : undefined);
  const missing =
    by === "server" && installed.length === 0
      ? t("serverMissing")
      : by === "provider" && !provider
        ? t("providerFirst")
        : null;
  const choose = (to: string) => {
    setBy(to);
    // A model belongs to what runs it.
    setModel("");
  };

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        const values: Record<string, string> = { by };
        if (by === "provider" && provider) values.provider = provider.id;
        if (by !== "device" && model) values.model = model;
        save.mutate(
          { unit: setting.id, values, password: null },
          {
            onSuccess: () => {
              notify.saved();
              onSaved?.();
              onClose();
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{to("about")}</p>
      <Radio.Group label={to("by")} value={by} onChange={choose}>
        <div className="mt-2 flex flex-col gap-3">
          <Radio value="device" label={to("by_device")} description={t("deviceHint")} />
          <Radio
            value="server"
            label={to("by_server")}
            description={
              !local.data?.configured
                ? t("serviceMissing")
                : installed.length === 0
                  ? t("serverMissing")
                  : t("serverHint")
            }
            data-reason-shown
            disabled={installed.length === 0 && by !== "server"}
          />
          <Radio
            value="provider"
            label={to("by_provider")}
            description={shared.length === 0 ? t("providerMissing") : t("providerHint")}
            data-reason-shown
            disabled={shared.length === 0 && by !== "provider"}
          />
        </div>
      </Radio.Group>
      {by === "server" && installed.length > 0 && (
        <Select
          label={to("model")}
          data={[
            { value: "", label: tv("automatic"), always: true },
            ...installed.map((m) => ({ value: m.id, label: m.name })),
          ]}
          value={model}
          allowDeselect={false}
          onChange={(v) => setModel(v ?? "")}
        />
      )}
      {by === "provider" && shared.length > 0 && (
        <div className="grid gap-3 sm:grid-cols-2">
          <Select
            label={to("provider")}
            data={shared.map((p) => ({
              value: p.id,
              label: providerName(p),
              icon: <ProviderMark kind={p.kind} size={16} />,
            }))}
            value={provider?.id ?? null}
            allowDeselect={false}
            onChange={(id) => {
              setProviderId(id);
              setModel("");
            }}
          />
          <ModelSelect
            label={to("model")}
            provider={provider}
            use="transcription"
            usual={tv("usual")}
            value={model}
            onChange={setModel}
          />
        </div>
      )}
      {by === "device" && <Notice tone="warn">{t("devicePrivacy")}</Notice>}
      {save.isError && <Alert color="red">{errorMessage(save.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={save.isPending} disabled={missing !== null} reason={missing ?? undefined}>
          {tc("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
