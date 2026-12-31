"use client";

import { Button, Radio, Slider, Switch } from "@mantine/core";
import type { Schemas } from "@bragnan/sdk";
import { hasVoice } from "@bragnan/client/providers";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { AskAdministrators } from "@/components/AskAdministrators";
import { DisabledReason, Explained } from "@/components/Explain";
import { ModelSelect } from "@/components/ModelSelect";
import { Notice } from "@/components/Notice";
import { ProviderMark } from "@/components/ProviderMark";
import { Select } from "@/components/Select";
import { TalkSettings } from "@/components/talk/TalkSettings";
import { WakeSettings } from "@/components/wake/WakeSettings";
import { can } from "@/lib/access";
import {
  useLocalVoice,
  useMe,
  useProviderCatalog,
  useProviderName,
  useProviders,
  useProviderVoices,
  useSetVoiceSettings,
  useVoiceSettings,
  type VoiceSettings as VoiceSettingsDto,
} from "@/lib/api";
import { recognitionFalters } from "@/lib/dictation";
import { fieldErrors } from "@/lib/errors";
import { nameOf } from "@/lib/reference";
import { speaker } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { Card, ListSkeleton, useNotify } from "../ui";

type Mode = VoiceSettingsDto["mode"];
/** `instance`: what the administrators chose for everyone. */
type Listens = Mode | "instance";
type Change = Parameters<ReturnType<typeof useSetVoiceSettings>["mutate"]>[0];
type Errors = ReturnType<typeof fieldErrors>;

/**
 * Voice (VO-001, W-015, ADR-0287): what writes down what this person says, then what reads the answers to them. Two
 * choices: one may stay on this server while the other is the browser's.
 */
export function MyVoice() {
  const { data } = useVoiceSettings();
  if (!data) return <ListSkeleton rows={2} />;
  return (
    <div className="flex flex-col gap-4">
      <Listening
        key={JSON.stringify([data.as_instance, data.mode, data.provider_id, data.stt_model])}
        now={data}
      />
      <Speaking
        key={JSON.stringify([
          data.speak_mode,
          data.speak_provider_id,
          data.tts_model,
          data.voice,
          data.rate,
          data.speak_replies,
          data.conversation,
        ])}
        now={data}
      />
      <TalkSettings />
      <WakeSettings />
    </div>
  );
}

/** The settings as they are, to change a part of them. */
function asChange(now: VoiceSettingsDto): Change {
  const { everyone: _, local_available: __, system_told: ___, ...settings } = now;
  return settings;
}

/** The providers this person can use that do voice. */
function useVoiceProviders() {
  const providers = useProviders();
  const catalog = useProviderCatalog();
  return useMemo(
    () => (providers.data ?? []).filter((p) => hasVoice(p, catalog.data)),
    [catalog.data, providers.data],
  );
}

function ProviderPick({
  providers,
  value,
  onChange,
  error,
}: {
  providers: Schemas["ProviderDto"][];
  value: string | null;
  onChange: (id: string | null) => void;
  error?: string;
}) {
  const t = useTranslations("voice");
  const providerName = useProviderName();
  return (
    <Select
      label={t("provider")}
      data={providers.map((p) => ({
        value: p.id,
        label: providerName(p),
        icon: <ProviderMark kind={p.kind} size={16} />,
      }))}
      value={value}
      onChange={onChange}
      error={error}
      allowDeselect={false}
    />
  );
}

/** The device, this server or a provider, each with what it means; one that cannot be chosen says why. */
function Ways({
  label,
  value,
  onChange,
  error,
  first,
  hints,
  local,
  providers,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  error?: string;
  first?: ReactNode;
  /** What each means for what it does here: writing down, or reading aloud. */
  hints: Record<Mode, string>;
  /** Whether this server has a voice service. */
  local: boolean;
  providers: number;
}) {
  const t = useTranslations("voice.modes");
  return (
    <Radio.Group label={label} value={value} onChange={onChange} error={error}>
      <div className="mt-2 flex flex-col gap-3">
        {first}
        <Radio value="system" label={t("system")} description={hints.system} />
        <Radio
          value="local"
          label={t("local")}
          description={local ? hints.local : t("localMissing")}
          data-reason-shown
          disabled={!local}
        />
        <Radio
          value="provider"
          label={t("provider")}
          description={providers === 0 ? t("providerMissing") : hints.provider}
          data-reason-shown
          disabled={providers === 0}
        />
      </div>
    </Radio.Group>
  );
}

function Listening({ now }: { now: VoiceSettingsDto }) {
  const t = useTranslations("voice");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useSetVoiceSettings();
  const providers = useVoiceProviders();
  const providerName = useProviderName();
  const local = useLocalVoice(now.local_available);
  const me = useMe();
  const openSettings = useUi((s) => s.openSettings);
  const [by, setBy] = useState<Listens>(now.as_instance ? "instance" : now.mode);
  const [providerId, setProviderId] = useState(now.as_instance ? null : (now.provider_id ?? null));
  const [model, setModel] = useState(now.as_instance ? "" : (now.stt_model ?? ""));
  const [falters] = useState(() => recognitionFalters(navigator));
  const errs: Errors = fieldErrors(save.error, tc);
  // The recording of the demo can be older than this choice.
  const everyone: Partial<VoiceSettingsDto["everyone"]> = now.everyone ?? {};
  const forAll = everyone.mode ?? "system";
  /** What it comes down to. */
  const mode = by === "instance" ? forAll : by;
  const provider = providers.find((p) => p.id === providerId);
  const theirs = providers.find((p) => p.id === everyone.provider_id);
  const heard = {
    system: t("listen.now.system"),
    local: t("listen.now.local"),
    provider: t("listen.now.provider", { provider: theirs ? providerName(theirs) : t("modes.provider") }),
  };
  const installed = (local.data?.status?.models ?? []).filter((m) => m.kind === "stt" && m.installed);

  const body = (): Change => ({
    ...asChange(now),
    as_instance: by === "instance",
    mode,
    provider_id: by === "provider" ? providerId : null,
    stt_model: by === "local" || by === "provider" ? model || null : null,
  });

  return (
    <Card
      id="voice-settings"
      title={t("listen.title")}
      intro={t("listen.intro")}
      actions={
        can(me.data?.role, "models") && (
          <Explained info={t("listen.forAllInfo")}>
            <Button size="xs" variant="subtle" onClick={() => openSettings("voices")}>
              {t("listen.forAll")}
            </Button>
          </Explained>
        )
      }
    >
      <Ways
        label={t("listen.by")}
        hints={{
          system: t("modes.systemHint"),
          local: t("modes.localHint"),
          provider: t("modes.providerHint"),
        }}
        value={by}
        onChange={(v) => {
          setBy(v as Listens);
          // A model belongs to what runs it.
          setModel("");
        }}
        error={errs.mode}
        local={now.local_available}
        providers={providers.length}
        first={<Radio value="instance" label={t("listen.instance")} description={heard[forAll]} />}
      />
      {mode === "system" && <Notice tone="warn">{t("systemPrivacy")}</Notice>}
      {mode === "system" &&
        falters &&
        (now.local_available ? (
          <p className="m-0 text-xs text-muted">{t("systemFalters")}</p>
        ) : (
          <Notice tone="warn">
            <div className="flex flex-col items-start gap-2">
              {tc("composer.voice.device")}
              <AskAdministrators feature="voice" section="voices" needs="models" />
            </div>
          </Notice>
        ))}
      {by === "local" && (
        <div className="max-w-sm">
          <Select
            label={t("sttModel")}
            data={[
              { value: "", label: t("automatic"), always: true },
              ...installed.map((m) => ({ value: m.id, label: m.name })),
            ]}
            value={model}
            allowDeselect={false}
            onChange={(v) => setModel(v ?? "")}
          />
        </div>
      )}
      {by === "provider" && (
        <>
          <div className="grid gap-3 sm:grid-cols-2">
            <ProviderPick
              providers={providers}
              value={providerId}
              onChange={(id) => {
                setProviderId(id);
                setModel("");
              }}
              error={errs.provider_id}
            />
            <ModelSelect
              label={t("sttModel")}
              provider={provider}
              use="transcription"
              usual={t("usual")}
              value={model}
              onChange={setModel}
              error={errs.stt_model}
            />
          </div>
          <p className="m-0 text-xs text-muted">{t("listen.cost")}</p>
        </>
      )}
      <p className="m-0 text-xs text-muted">
        {t("privacy")} {t("privacyWaits")}
      </p>
      <Button
        className="self-start"
        loading={save.isPending}
        onClick={() => save.mutate(body(), { onSuccess: () => notify.saved(), onError: notify.error })}
      >
        {tc("common.save")}
      </Button>
    </Card>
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

function Speaking({ now }: { now: VoiceSettingsDto }) {
  const t = useTranslations("voice");
  const tc = useTranslations();
  const locale = useLocale();
  const notify = useNotify();
  const save = useSetVoiceSettings();
  const providers = useVoiceProviders();
  const local = useLocalVoice(now.local_available);
  const browserVoices = useBrowserVoices();
  const [mode, setMode] = useState<Mode>(now.speak_mode ?? now.mode);
  const [providerId, setProviderId] = useState(now.speak_provider_id ?? null);
  const [model, setModel] = useState(now.tts_model ?? "");
  const [voice, setVoice] = useState(now.voice ?? "");
  const [rate, setRate] = useState(now.rate);
  const [replies, setReplies] = useState(now.speak_replies);
  const [goesOn, setGoesOn] = useState(now.conversation);
  const errs: Errors = fieldErrors(save.error, tc);
  const provider = providers.find((p) => p.id === providerId);
  const installed = (local.data?.status?.models ?? []).filter((m) => m.kind === "tts" && m.installed);
  const lang = locale.split("-")[0] ?? "en";
  const own = browserVoices.filter((v) => v.lang.toLowerCase().startsWith(lang));

  const body = (): Change => ({
    ...asChange(now),
    speak_mode: mode,
    speak_provider_id: mode === "provider" ? providerId : null,
    tts_model: mode === "provider" ? model || null : null,
    voice: voice || null,
    rate,
    speak_replies: replies,
    conversation: replies && goesOn,
  });
  const tryIt = () =>
    save.mutate(body(), {
      onSuccess: (s) =>
        void speaker.speak(t("sample"), {
          mode: s.speak_mode ?? s.mode,
          lang: locale,
          rate: s.rate,
          voice: s.voice,
          onError: notify.error,
        }),
      onError: notify.error,
    });

  return (
    <Card id="voice-speaks" title={t("speak.title")} intro={t("speak.intro")}>
      <div className="flex flex-col gap-3">
        <Switch
          label={t("speakReplies")}
          description={t("speakRepliesHint")}
          checked={replies}
          onChange={(e) => setReplies(e.currentTarget.checked)}
        />
        <DisabledReason reason={replies ? null : t("conversationNeeds")}>
          <Switch
            label={t("conversation")}
            description={t("conversationHint")}
            checked={replies && goesOn}
            disabled={!replies}
            onChange={(e) => setGoesOn(e.currentTarget.checked)}
          />
        </DisabledReason>
      </div>
      <Ways
        label={t("speak.by")}
        hints={{
          system: t("speak.hints.system"),
          local: t("speak.hints.local"),
          provider: t("speak.hints.provider"),
        }}
        value={mode}
        onChange={(v) => {
          setMode(v as Mode);
          // Models and voices belong to a way.
          setModel("");
          setVoice("");
        }}
        error={errs.speak_mode}
        local={now.local_available}
        providers={providers.length}
      />
      {mode === "provider" && (
        <>
          <div className="grid gap-3 sm:grid-cols-3">
            <ProviderPick
              providers={providers}
              value={providerId}
              onChange={(id) => {
                setProviderId(id);
                setModel("");
                setVoice("");
              }}
              error={errs.speak_provider_id}
            />
            <ModelSelect
              label={t("ttsModel")}
              provider={provider}
              use="speech"
              usual={t("usual")}
              value={model}
              onChange={setModel}
              error={errs.tts_model}
            />
            <ProviderVoice provider={provider} value={voice} onChange={setVoice} error={errs.voice} />
          </div>
          <p className="m-0 text-xs text-muted">{t("speak.cost")}</p>
        </>
      )}
      {mode === "local" &&
        (installed.length > 0 ? (
          <div className="max-w-sm">
            <Select
              label={t("voiceName")}
              data={[
                { value: "", label: t("automaticVoice"), always: true },
                ...installed.map((m) => ({
                  value: m.id,
                  label: m.name,
                  hint: [
                    m.languages.map((l) => nameOf("language", l, locale)).join(", "),
                    m.gender && t(`gender.${m.gender}`),
                  ]
                    .filter(Boolean)
                    .join(" · "),
                })),
              ]}
              value={voice}
              allowDeselect={false}
              onChange={(v) => setVoice(v ?? "")}
            />
          </div>
        ) : (
          local.data?.status && <Notice tone="warn">{t("speak.none")}</Notice>
        ))}
      {mode === "system" && own.length > 0 && (
        <div className="max-w-sm">
          <Select
            label={t("voiceName")}
            data={[
              { value: "", label: t("automaticVoice"), always: true },
              ...own.map((v) => ({ value: v.name, label: v.name })),
            ]}
            value={own.some((v) => v.name === voice) ? voice : ""}
            allowDeselect={false}
            onChange={(v) => setVoice(v ?? "")}
          />
        </div>
      )}
      <div className="max-w-sm pb-4">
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
      <div className="flex flex-wrap gap-2">
        <Button
          loading={save.isPending}
          onClick={() => save.mutate(body(), { onSuccess: () => notify.saved(), onError: notify.error })}
        >
          {tc("common.save")}
        </Button>
        <Button variant="default" onClick={tryIt} disabled={save.isPending}>
          {t("try")}
        </Button>
      </div>
    </Card>
  );
}
