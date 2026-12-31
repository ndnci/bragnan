"use client";

import { Button, Radio, Slider, Switch } from "@mantine/core";
import type { Schemas } from "@bragnan/sdk";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { hasVoice } from "@bragnan/client/providers";
import { useEffect, useMemo, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import { DisabledReason } from "@/components/Explain";
import { can } from "@/lib/access";
import {
  useBenchmarkVoiceModel,
  useInstallVoiceModel,
  useLocalVoice,
  useMe,
  useProviderCatalog,
  useProviderName,
  useProviders,
  useProviderVoices,
  useRemoveVoiceModel,
  useSetVoiceSettings,
  useVoiceSettings,
  type LocalVoice,
  type VoiceSettings as VoiceSettingsDto,
} from "@/lib/api";
import { recognitionFalters } from "@/lib/dictation";
import { fieldErrors } from "@/lib/errors";
import { speaker } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { ProviderMark } from "../ProviderMark";
import { GuideLink, InfoBadge } from "../Explain";
import { Card, ListSkeleton, useNotify } from "./ui";
import { Select } from "../Select";
import { ModelSelect } from "../ModelSelect";
import { TalkSettings } from "../talk/TalkSettings";
import { WakeSettings } from "../wake/WakeSettings";
import { OptionCard } from "./OptionsSettings";

type Mode = VoiceSettingsDto["mode"];
type LocalModel = NonNullable<LocalVoice["status"]>["models"][number];

/**
 * Voice (VO-001, W-015): how speech becomes text and back, for this person. The browser's own
 * speech is free but may go to its vendor; the instance's voice keeps audio on this server; a
 * model provider is chosen on purpose and bills it.
 */
export function VoiceSettings() {
  const { data } = useVoiceSettings();
  if (!data) return <ListSkeleton rows={2} />;
  return (
    <div className="flex flex-col gap-4">
      <VoiceForm
        key={`${data.mode}-${data.provider_id}-${data.voice}-${data.rate}-${data.speak_replies}-${data.conversation}`}
        initial={data}
      />
      <TalkSettings />
      <WakeSettings />
    </div>
  );
}

/** The browser's voices, once it has listed them. */
function useBrowserVoices() {
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  useEffect(() => {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
    const synth = window.speechSynthesis;
    const load = () => setVoices(synth.getVoices());
    synth.addEventListener("voiceschanged", load);
    const timer = window.setTimeout(load, 0);
    return () => {
      synth.removeEventListener("voiceschanged", load);
      window.clearTimeout(timer);
    };
  }, []);
  return voices;
}

/** The voices a provider reads with; one without a list leaves a name to type. */
function ProviderVoice({
  provider,
  value,
  onChange,
  error,
}: {
  provider: Schemas["ProviderDto"] | undefined;
  value: string;
  onChange: (voice: string) => void;
  error?: string;
}) {
  const t = useTranslations("voice");
  const voices = useProviderVoices(provider?.id ?? null);
  const listed = (voices.data ?? []).map((v) => ({
    value: v.id,
    label: v.name,
    hint: v.description ?? undefined,
  }));
  const own = value && !listed.some((v) => v.value === value) ? [{ value, label: value }] : [];
  const none = !!provider && !voices.isPending && listed.length === 0;
  return (
    <Select
      label={t("voiceName")}
      description={none ? t("voicesNone") : undefined}
      data={[{ value: "", label: t("usual"), always: true }, ...own, ...listed]}
      value={value}
      allowDeselect={false}
      creatable={none}
      onChange={(v) => onChange(v ?? "")}
      error={error}
    />
  );
}

function VoiceForm({ initial }: { initial: VoiceSettingsDto }) {
  const t = useTranslations("voice");
  const tc = useTranslations();
  const locale = useLocale();
  const notify = useNotify();
  const save = useSetVoiceSettings();
  const providers = useProviders();
  const catalog = useProviderCatalog();
  const providerName = useProviderName();
  const local = useLocalVoice(initial.local_available);
  const browserVoices = useBrowserVoices();
  const me = useMe();
  const openSettings = useUi((s) => s.openSettings);
  const [mode, setMode] = useState<Mode>(initial.mode);
  const [providerId, setProviderId] = useState<string | null>(initial.provider_id ?? null);
  const [sttModel, setSttModel] = useState(initial.stt_model ?? "");
  const [ttsModel, setTtsModel] = useState(initial.tts_model ?? "");
  const [voice, setVoice] = useState(initial.voice ?? "");
  const [rate, setRate] = useState(initial.rate);
  const [speakReplies, setSpeakReplies] = useState(initial.speak_replies);
  const [conversation, setConversation] = useState(initial.conversation);
  const errs = fieldErrors(save.error, tc);
  const [falters] = useState(() => recognitionFalters(navigator));

  // Providers that can do voice, as their kind says.
  const voiceProviders = useMemo(() => {
    return (providers.data ?? []).filter((p) => hasVoice(p, catalog.data));
  }, [catalog.data, providers.data]);

  const provider = voiceProviders.find((p) => p.id === providerId);

  const installed = (kind: "stt" | "tts") =>
    (local.data?.status?.models ?? []).filter((m) => m.kind === kind && m.installed);
  const lang = locale.split("-")[0] ?? "en";

  const body = (): Parameters<typeof save.mutate>[0] => ({
    mode,
    provider_id: mode === "provider" ? providerId : null,
    stt_model: mode === "system" ? null : sttModel || null,
    tts_model: mode === "provider" ? ttsModel || null : null,
    voice: voice || null,
    rate,
    speak_replies: speakReplies,
    conversation: speakReplies && conversation,
  });

  const changeMode = (m: Mode) => {
    setMode(m);
    // Models and voices belong to a mode.
    setSttModel("");
    setTtsModel("");
    setVoice("");
  };

  const tryVoice = () =>
    save.mutate(body(), {
      onSuccess: (s) =>
        void speaker.speak(t("sample"), {
          mode: s.mode,
          lang: locale,
          rate: s.rate,
          voice: s.voice,
          onError: notify.error,
        }),
      onError: notify.error,
    });

  return (
    <Card
      id="voice-settings"
      title={t("title")}
      intro={t("intro")}
      actions={
        can(me.data?.role, "models") && (
          <Button size="xs" variant="subtle" onClick={() => openSettings("voices")}>
            {t("manageModels")}
          </Button>
        )
      }
    >
      <Radio.Group label={t("mode")} value={mode} onChange={(v) => changeMode(v as Mode)} error={errs.mode}>
        <div className="mt-2 flex flex-col gap-3">
          <Radio value="system" label={t("modes.system")} description={t("modes.systemHint")} />
          <Radio
            value="local"
            label={t("modes.local")}
            description={initial.local_available ? t("modes.localHint") : t("modes.localMissing")}
            data-reason-shown
            disabled={!initial.local_available}
          />
          <Radio
            value="provider"
            label={t("modes.provider")}
            description={voiceProviders.length === 0 ? t("modes.providerMissing") : t("modes.providerHint")}
            data-reason-shown
            disabled={voiceProviders.length === 0}
          />
        </div>
      </Radio.Group>

      {mode === "system" && (
        <p className="m-0 rounded-xl border border-warn/40 p-3 text-xs" role="note">
          {t("systemPrivacy")}
        </p>
      )}
      {mode === "system" &&
        falters &&
        (initial.local_available ? (
          <p className="m-0 text-xs text-muted">{t("systemFalters")}</p>
        ) : (
          <Notice tone="warn">{tc("composer.voice.device")}</Notice>
        ))}

      {mode === "provider" && (
        <div className="flex flex-col gap-3">
          <Select
            label={t("provider")}
            data={voiceProviders.map((p) => ({
              value: p.id,
              label: providerName(p),
              icon: <ProviderMark kind={p.kind} size={16} />,
            }))}
            value={providerId}
            onChange={(id) => {
              setProviderId(id);
              // Models and voices belong to a provider.
              setSttModel("");
              setTtsModel("");
              setVoice("");
            }}
            error={errs.provider_id}
            allowDeselect={false}
            className="max-w-sm"
          />
          <div className="grid gap-3 sm:grid-cols-3">
            <ModelSelect
              label={t("sttModel")}
              provider={provider}
              use="transcription"
              usual={t("usual")}
              value={sttModel}
              onChange={setSttModel}
              error={errs.stt_model}
            />
            <ModelSelect
              label={t("ttsModel")}
              provider={provider}
              use="speech"
              usual={t("usual")}
              value={ttsModel}
              onChange={setTtsModel}
              error={errs.tts_model}
            />
            <ProviderVoice provider={provider} value={voice} onChange={setVoice} error={errs.voice} />
          </div>
          <p className="m-0 text-xs text-muted">{t("providerCost")}</p>
        </div>
      )}

      {mode === "local" && (
        <div className="grid gap-3 sm:grid-cols-2">
          <Select
            label={t("sttModel")}
            placeholder={t("automatic")}
            data={installed("stt").map((m) => ({ value: m.id, label: m.name }))}
            value={sttModel || null}
            onChange={(v) => setSttModel(v ?? "")}
            clearable
            nothingFoundMessage={t("noneInstalled")}
          />
          <Select
            label={t("voiceName")}
            placeholder={t("automaticVoice")}
            data={installed("tts").map((m) => ({
              value: m.id,
              label: `${m.name} · ${m.languages.join(", ")}${m.gender ? ` · ${t(`gender.${m.gender}`)}` : ""}`,
            }))}
            value={voice || null}
            onChange={(v) => setVoice(v ?? "")}
            clearable
            nothingFoundMessage={t("noneInstalled")}
          />
        </div>
      )}

      {mode === "system" && browserVoices.length > 0 && (
        <Select
          label={t("voiceName")}
          placeholder={t("automaticVoice")}
          data={browserVoices
            .filter((v) => v.lang.toLowerCase().startsWith(lang))
            .map((v) => ({ value: v.name, label: v.name }))}
          value={voice || null}
          onChange={(v) => setVoice(v ?? "")}
          clearable
          className="max-w-sm"
        />
      )}

      <div className="max-w-sm">
        <p id="voice-rate" className="m-0 mb-2 text-sm font-medium">
          {t("rate")}
        </p>
        <Slider
          aria-labelledby="voice-rate"
          thumbLabel={t("rate")}
          min={0.5}
          max={2}
          step={0.1}
          value={rate}
          onChange={setRate}
          label={(v) => `×${v.toFixed(1)}`}
          marks={[
            { value: 0.5, label: "×0.5" },
            { value: 1, label: "×1" },
            { value: 2, label: "×2" },
          ]}
        />
      </div>

      <div className="mt-3 flex flex-col gap-3">
        <Switch
          label={t("speakReplies")}
          description={t("speakRepliesHint")}
          checked={speakReplies}
          onChange={(e) => setSpeakReplies(e.currentTarget.checked)}
        />
        <DisabledReason reason={speakReplies ? null : t("conversationNeeds")}>
          <Switch
            label={t("conversation")}
            description={t("conversationHint")}
            checked={speakReplies && conversation}
            disabled={!speakReplies}
            onChange={(e) => setConversation(e.currentTarget.checked)}
          />
        </DisabledReason>
      </div>

      <p className="m-0 text-xs text-muted">
        {t("privacy")} {t("privacyWaits")}
      </p>

      <div className="flex flex-wrap gap-2">
        <Button
          loading={save.isPending}
          onClick={() => save.mutate(body(), { onSuccess: () => notify.saved(), onError: notify.error })}
        >
          {tc("common.save")}
        </Button>
        <Button variant="default" onClick={tryVoice} disabled={save.isPending}>
          {t("try")}
        </Button>
      </div>
    </Card>
  );
}

/** Administration → Voice models: the instance's voice service, its machine and what is installed. */
export const VoiceModelsSettings = () => (
  <div className="flex flex-col gap-4">
    <InstanceVoice />
    <OptionCard id="wake" />
  </div>
);

function InstanceVoice() {
  const t = useTranslations("voice.local");
  const ts = useTranslations("server");
  const openSettings = useUi((s) => s.openSettings);
  const format = useFormatter();
  const { data } = useLocalVoice();
  if (!data) return <ListSkeleton rows={2} />;
  if (!data.configured) {
    return (
      <Card id="voice-local" title={t("title")} intro={t("notConfigured")}>
        <Button size="compact-sm" className="self-start" onClick={() => openSettings("server")}>
          {ts("open")}
        </Button>
        <GuideLink page="docs/operations/voice#turn-it-on-docker-compose" />
      </Card>
    );
  }
  const hw = data.status?.hardware;
  const gb = (mb: number) =>
    format.number(mb / 1024, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
  return (
    <Card id="voice-local" title={t("title")} intro={t("intro")}>
      {!data.reachable || !data.status || !hw ? (
        <Notice tone="warn">{t("unreachable")}</Notice>
      ) : (
        <>
          <p className="m-0 text-xs text-muted" data-testid="voice-hardware">
            {t("hardware", {
              cores: hw.cores,
              arch: hw.arch,
              memory: gb(hw.memory_mb),
              disk: hw.disk_free_mb == null ? "?" : gb(hw.disk_free_mb),
            })}
            {hw.gpu ? ` ${t("gpuUnused")}` : ""}
          </p>
          <p className="m-0 text-xs text-muted">{t("honest")}</p>
          {(["stt", "who", "tts"] as const)
            .map((kind) => ({ kind, models: data.status!.models.filter((m) => m.kind === kind) }))
            // A voice service older than this app has no model of the last kind.
            .filter(({ models }) => models.length > 0)
            .map(({ kind, models }) => (
              <div key={kind} className="flex flex-col gap-2">
                <h4 className="m-0 text-sm font-semibold">{t(`${kind}Title`)}</h4>
                {kind === "who" && <p className="m-0 text-xs text-muted">{t("whoIntro")}</p>}
                <ul className="m-0 flex list-none flex-col gap-2 p-0">
                  {models.map((m) => (
                    <ModelRow
                      key={m.id}
                      model={m}
                      canManage={data.can_manage}
                      installing={data.installing.includes(m.id)}
                      failed={data.failed.find((f) => f.model === m.id)?.error}
                    />
                  ))}
                </ul>
              </div>
            ))}
        </>
      )}
    </Card>
  );
}

const ratingColor = { suited: "teal", limited: "yellow", not_recommended: "red" } as const;

function ModelRow({
  model,
  canManage,
  installing,
  failed,
}: {
  model: LocalModel;
  canManage: boolean;
  installing: boolean;
  failed?: string;
}) {
  const t = useTranslations("voice.local");
  const tv = useTranslations("voice");
  const format = useFormatter();
  const notify = useNotify();
  const install = useInstallVoiceModel();
  const remove = useRemoveVoiceModel();
  const bench = useBenchmarkVoiceModel();
  const rating = model.assessment.rating as keyof typeof ratingColor;
  const size = format.number(model.size / 2 ** 20, {
    style: "unit",
    unit: "megabyte",
    maximumFractionDigits: 0,
  });
  const host = (() => {
    try {
      return new URL(model.source).host;
    } catch {
      return model.source;
    }
  })();
  const progress = model.receiving
    ? Math.round((model.receiving.received / model.receiving.total) * 100)
    : null;

  return (
    <li
      className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border border-line px-3 py-2"
      data-testid={`voice-model-${model.id}`}
    >
      <div className="words">
        <p className="m-0 text-sm font-medium">
          {model.name}
          <span className="ms-2 text-xs font-normal text-muted">
            {model.languages.includes("multi") ? t("multilingual") : model.languages.join(", ")}
            {model.gender ? ` · ${tv(`gender.${model.gender}`)}` : ""} · {size} · {model.license}
          </span>
        </p>
        {model.assessment.reasons.length > 0 && (
          <p className="m-0 text-xs text-muted">
            {model.assessment.reasons.map((r) => t(`reasons.${r}`)).join(" ")}
          </p>
        )}
        {failed && !model.installed && <Notice role="alert">{t("failed", { error: failed })}</Notice>}
        {bench.data && (
          <p className="m-0 text-xs text-muted" role="status">
            {t(bench.data.factor < 1 ? "benchFast" : "benchSlow", {
              factor: format.number(bench.data.factor, { maximumFractionDigits: 2 }),
            })}
          </p>
        )}
      </div>
      <InfoBadge info={t(`ratingInfo.${rating}`)} color={ratingColor[rating] ?? "gray"} variant="light">
        {t(`rating.${rating}`)}
      </InfoBadge>
      {model.installed ? (
        <InfoBadge info={t("installedInfo")} color="teal" variant="outline">
          {t("installed")}
        </InfoBadge>
      ) : progress !== null || installing ? (
        <InfoBadge info={t("receivingInfo")} color="blue" variant="outline">
          {progress !== null ? t("receiving", { percent: progress }) : t("waiting")}
        </InfoBadge>
      ) : null}
      {canManage &&
        (model.installed ? (
          <>
            {model.kind !== "who" && (
              <Button
                size="compact-sm"
                variant="default"
                loading={bench.isPending}
                onClick={() => bench.mutate(model.id, { onError: notify.error })}
              >
                {t("measure")}
              </Button>
            )}
            <Button
              size="compact-sm"
              variant="subtle"
              color="red"
              loading={remove.isPending}
              onClick={async () => {
                const asked = {
                  message: t("removeConfirm", { name: model.name }),
                  confirmLabel: t("remove"),
                };
                if (!(await confirmAction(asked))) return;
                remove.mutate(model.id, { onError: notify.error });
              }}
            >
              {t("remove")}
            </Button>
          </>
        ) : (
          !installing &&
          progress === null && (
            <Button
              size="compact-sm"
              variant="light"
              loading={install.isPending}
              onClick={async () => {
                const asked = t("installConfirm", { name: model.name, size, host, license: model.license });
                const message =
                  rating === "not_recommended" ? (
                    <>
                      <p className="m-0">{asked}</p>
                      <p className="m-0 mt-2">{t("notRecommendedWarning")}</p>
                    </>
                  ) : (
                    asked
                  );
                if (!(await confirmAction({ message, confirmLabel: t("install"), danger: false }))) return;
                install.mutate(model.id, { onError: notify.error });
              }}
            >
              {t("install")}
            </Button>
          )
        ))}
    </li>
  );
}
