"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useOffered } from "@/lib/access";
import { useProviderName, useProviders, useSetTalk, useTalk } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { DisabledReason } from "../Explain";
import { Card } from "../panels/ui";
import { ProviderMark } from "../ProviderMark";
import { Select } from "../Select";

/** With what Bragnan is talked with in real time (ADR-0203). Nothing to choose while it is off. */
export function TalkSettings() {
  const t = useTranslations("talk");
  const tc = useTranslations();
  const offered = useOffered("live_talk");
  const talk = useTalk(offered).data;
  const save = useSetTalk();
  const providers = useProviders();
  const providerName = useProviderName();
  const openTalk = useUi((s) => s.setTalkOpen);
  /** What was just chosen, until the server has kept it. */
  const [chosen, setChosen] = useState<NonNullable<typeof talk>["choice"] | null>(null);
  if (!offered || !talk) return null;
  const choice = chosen ?? talk.choice;
  const choose = (wanted: typeof choice) => {
    setChosen(wanted);
    save.mutate(wanted, { onSettled: () => setChosen(null) });
  };
  const usable = talk.services.filter((s) => !s.masked);
  const service = usable.find((s) => s.provider_id === choice.provider_id);
  const usual = { value: "", label: t("settings.usual"), always: true };
  return (
    <Card
      id="talk-settings"
      title={t("settings.title")}
      intro={t("settings.intro")}
      actions={
        <Button
          size="xs"
          variant="default"
          disabled={!usable.length}
          data-reason-shown
          onClick={() => openTalk(true)}
        >
          {t("settings.open")}
        </Button>
      }
    >
      {usable.length === 0 ? (
        <Alert color="yellow" title={t("none")}>
          {talk.services.length ? t("allMasked") : t("noneHow")}
        </Alert>
      ) : (
        <div className="grid gap-3 sm:grid-cols-3">
          <Select
            label={t("settings.service")}
            data={[
              usual,
              ...usable.map((s) => {
                const provider = providers.data?.find((p) => p.id === s.provider_id);
                return {
                  value: s.provider_id,
                  label: provider ? providerName(provider) : s.provider_id,
                  icon: provider ? <ProviderMark kind={provider.kind} size={16} /> : undefined,
                };
              }),
            ]}
            value={service?.provider_id ?? ""}
            allowDeselect={false}
            // Models and voices belong to a service.
            onChange={(id) => choose({ provider_id: id || null, model: null, voice: null })}
          />
          <DisabledReason reason={service ? null : t("settings.pickService")} className="block">
            <Select
              label={t("settings.model")}
              data={[usual, ...(service?.models ?? []).map((m) => ({ value: m.id, label: m.name }))]}
              value={choice.model ?? ""}
              allowDeselect={false}
              disabled={!service}
              onChange={(model) => choose({ ...choice, model: model || null })}
            />
          </DisabledReason>
          <DisabledReason reason={service ? null : t("settings.pickService")} className="block">
            <Select
              label={t("settings.voice")}
              data={[
                usual,
                ...(service?.voices ?? []).map((v) => ({
                  value: v,
                  label: v.charAt(0).toUpperCase() + v.slice(1),
                })),
              ]}
              value={choice.voice ?? ""}
              allowDeselect={false}
              disabled={!service}
              onChange={(voice) => choose({ ...choice, voice: voice || null })}
            />
          </DisabledReason>
        </div>
      )}
      {save.isError && <Alert color="red">{errorMessage(save.error, tc)}</Alert>}
      <p className="m-0 text-xs text-muted">{t("settings.paid")}</p>
    </Card>
  );
}
