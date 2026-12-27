"use client";

import { Anchor, Button, Progress, SegmentedControl, Switch } from "@mantine/core";
import type { Schemas } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Notice } from "@/components/Notice";
import { useCan } from "@/lib/access";
import {
  useCancelEmbeddingModel,
  useEmbeddingSettings,
  useInstallEmbeddingModel,
  useMe,
  useProviderName,
  useProviders,
  useRemoveEmbeddingModel,
  useSetEmbeddingSettings,
} from "@/lib/api";
import {
  firstTab,
  hostOf,
  installBlocked,
  isBusy,
  modelName,
  ordered,
  percent,
  reindexing,
  removeBlocked,
} from "@/lib/embeddingModels";
import { fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { ProviderMark } from "../ProviderMark";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Card, PanelSkeleton, useNotify } from "./ui";
import { Select } from "../Select";
import { ModelSelect } from "../ModelSelect";

type Settings = Schemas["EmbeddingSettingsDto"];
type Model = Schemas["LocalModelDto"];
type Tab = "local" | "provider" | "off";

const ratingColor = { suited: "teal", limited: "yellow", not_recommended: "red" } as const;

/** A refusal names a field (a model in use): say that, or what went wrong in general. */
function useFail() {
  const tc = useTranslations();
  const notify = useNotify();
  return (e: unknown) => {
    const [first] = Object.values(fieldErrors(e, tc));
    if (first) notify.warn(first);
    else notify.error(e);
  };
}

/** Administration → Memory search: how search finds texts by meaning (M-004, ADR-0062). */
export function EmbeddingsSettings() {
  const t = useTranslations("settings.embeddings");
  const me = useMe();
  const admin = useCan("models");
  const settings = useEmbeddingSettings(admin);
  const [tab, setTab] = useState<Tab | null>(null);

  if (!me.data) return <PanelSkeleton />;
  if (!admin) return <Card id="embeddings-title" title={t("title")} intro={t("adminOnly")} />;
  if (!settings.data) return <PanelSkeleton />;
  const s = settings.data;
  const shown = tab ?? firstTab(s);

  return (
    <Card id="embeddings-title" title={t("title")} intro={t("intro")}>
      <SearchState s={s} />
      <SegmentedControl
        data-views
        size="xs"
        value={shown}
        onChange={(v) => setTab(v as Tab)}
        data={[
          { value: "local", label: t("modes.local") },
          { value: "provider", label: t("modes.provider") },
          { value: "off", label: t("modes.off") },
        ]}
      />
      <Meaning s={s} choice={shown} />
      {shown === "local" && <LocalModels s={s} />}
      {shown === "provider" && <ProviderForm s={s} />}
      {shown === "off" && <WordsOnly s={s} />}
    </Card>
  );
}

/** What a choice changes: what is found, who reads the texts, and what the server gives for it. */
function Meaning({ s, choice }: { s: Settings; choice: Tab }) {
  const t = useTranslations("settings.embeddings.means");
  const format = useFormatter();
  // The one in use, or the one most servers would take.
  const model = s.local.models.find((m) => m.in_use) ?? s.local.models.find((m) => m.tier === "recommended");
  const memory = model?.memory_mb
    ? format.number(model.memory_mb, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 })
    : null;
  const server =
    choice === "provider" || !model || !memory
      ? t(choice === "provider" ? "provider.server" : "serverAny", { choice })
      : t(`${choice}.server`, { memory, name: model.name });
  return (
    <dl
      className="m-0 grid grid-cols-1 gap-x-4 gap-y-1 text-xs sm:grid-cols-[max-content_1fr] sm:gap-y-1.5"
      data-testid="embeddings-meaning"
    >
      <dt className="text-muted">{t("found")}</dt>
      <dd className="m-0 max-sm:mb-1.5">{t(`${choice}.found`)}</dd>
      <dt className="text-muted">{t("texts")}</dt>
      <dd className="m-0 max-sm:mb-1.5">{t(`${choice}.texts`)}</dd>
      <dt className="text-muted">{t("server")}</dt>
      <dd className="m-0">{server}</dd>
    </dl>
  );
}

/** What search uses now, and how far the texts are indexed for a new model. */
function SearchState({ s }: { s: Settings }) {
  const t = useTranslations("settings.embeddings");
  const model = s.state.model;
  const pct = s.total > 0 ? Math.floor((s.covered / s.total) * 100) : 100;
  const problem = s.state.reason_code;
  const name = (id: string) => modelName(id, s.local.models);
  // While texts are indexed for a new model, search still uses the previous one.
  const current = model && reindexing(s) && s.state.active ? s.state.active : model;
  return (
    <div className="flex flex-col gap-2 rounded-xl bg-surface px-3 py-2" data-testid="embeddings-state">
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className="text-muted">{t("state")}</span>
        {model ? (
          <>
            <InfoBadge info={t("modelInfo")} size="sm" variant="light" color="accent">
              {name(current ?? model)}
            </InfoBadge>
            <InfoBadge
              info={s.state.local ? t("localInfo") : t("remoteInfo")}
              size="sm"
              variant="outline"
              color={s.state.local ? "accent" : "yellow"}
            >
              {s.state.local ? t("local") : t("remote")}
            </InfoBadge>
          </>
        ) : (
          <InfoBadge info={t("unavailableInfo")} size="sm" variant="light" color="gray">
            {t("unavailable")}
          </InfoBadge>
        )}
      </div>
      {!model && problem && problem !== "off" && (
        <Notice tone="warn" role="status">
          {t.has(`problems.${problem}`) ? t(`problems.${problem}`) : s.state.reason}
        </Notice>
      )}
      {model && reindexing(s) && (
        <div className="flex flex-col gap-1">
          <p className="m-0 text-xs text-muted">
            {s.state.active ? t("switching", { model: name(model) }) : t("indexing")}
          </p>
          <Progress value={pct} color="accent" size="sm" aria-label={t("coverage")} />
          <span className="text-[11px] text-muted">{t("covered", { done: s.covered, total: s.total })}</span>
        </div>
      )}
    </div>
  );
}

/** The models that run on this server: install, follow, use and remove them with buttons. */
function LocalModels({ s }: { s: Settings }) {
  const t = useTranslations("settings.embeddings");
  const format = useFormatter();
  const machine = s.local.machine;
  const engine = s.local.engine;
  const gb = (mb: number) =>
    format.number(mb / 1024, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-xs text-muted">{t("localIntro")}</p>
      {engine !== "ready" && (
        <Notice tone="warn" role="status" data-testid="embeddings-engine">
          {t(`engine.${engine === "build" || engine === "library" ? engine : "worker"}`)}
        </Notice>
      )}
      {machine && (
        <p className="m-0 text-xs text-muted" data-testid="embeddings-machine">
          {t("machine", {
            cores: machine.cores,
            memory: gb(machine.memory_mb),
            disk: machine.disk_free_mb == null ? "?" : gb(machine.disk_free_mb),
          })}
        </p>
      )}
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {ordered(s.local.models).map((m) => (
          <ModelRow key={m.id} s={s} model={m} />
        ))}
      </ul>
    </div>
  );
}

type Ask = "install" | "use" | "remove" | null;

function ModelRow({ s, model }: { s: Settings; model: Model }) {
  const t = useTranslations("settings.embeddings");
  const format = useFormatter();
  const fail = useFail();
  const notify = useNotify();
  const install = useInstallEmbeddingModel();
  const sure = useSure();
  const cancel = useCancelEmbeddingModel();
  const remove = useRemoveEmbeddingModel();
  const save = useSetEmbeddingSettings();
  const [ask, setAsk] = useState<Ask>(null);
  const mb = (bytes: number) =>
    format.number(bytes / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 });
  const size = mb(model.size);
  const host = hostOf(model.source);
  const progress = percent(model);
  const busy = isBusy(model);
  const installed = model.state === "installed";
  const rating = model.assessment?.rating as keyof typeof ratingColor | undefined;
  const engineOff = installBlocked(s);
  const stays = removeBlocked(model);
  const languages = model.languages.includes("multi")
    ? t("multilingual")
    : model.languages.map((l) => l.toUpperCase()).join(", ");
  const details = [
    model.languages.length > 0 ? languages : null,
    model.size > 0 ? size : null,
    model.memory_mb ? t("memoryNeed", { memory: mb(model.memory_mb * 2 ** 20) }) : null,
    model.license,
  ].filter(Boolean);
  const close = () => setAsk(null);

  return (
    <li
      className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2"
      data-testid={`embedding-model-${model.id}`}
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <div className="min-w-0 flex-[1_1_220px]">
          <div className="flex flex-wrap items-center gap-2 text-sm font-medium">
            {model.name}
            {model.tier ? (
              <InfoBadge
                info={t(`tierInfo.${model.tier}`)}
                size="xs"
                variant={model.tier === "recommended" ? "filled" : "light"}
                color={model.tier === "recommended" ? "accent" : "gray"}
              >
                {t(`tiers.${model.tier}`)}
              </InfoBadge>
            ) : (
              <InfoBadge info={t("byHandInfo")} size="xs" variant="light" color="gray">
                {t("byHand")}
              </InfoBadge>
            )}
          </div>
          {details.length > 0 && <p className="m-0 text-xs text-muted">{details.join(" · ")}</p>}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {rating && !installed && (
            <InfoBadge info={t(`ratingInfo.${rating}`)} size="sm" color={ratingColor[rating]} variant="light">
              {t(`rating.${rating}`)}
            </InfoBadge>
          )}
          {model.in_use ? (
            <InfoBadge info={t("inUseInfo")} size="sm" color="accent" variant="outline">
              {t("inUse")}
            </InfoBadge>
          ) : (
            installed && (
              <InfoBadge info={t("installedInfo")} size="sm" color="teal" variant="outline">
                {t("installed")}
              </InfoBadge>
            )
          )}
          {installed && !model.in_use && (
            <Button size="compact-sm" variant="light" onClick={() => setAsk("use")}>
              {t("use")}
            </Button>
          )}
          {installed && (
            <DisabledReason reason={stays ? t(`removeBlocked.${stays}`) : null}>
              <Button
                size="compact-sm"
                variant="subtle"
                color="red"
                disabled={!!stays}
                onClick={() => setAsk("remove")}
              >
                {t("remove")}
              </Button>
            </DisabledReason>
          )}
          {!installed && !busy && model.tier && (
            <DisabledReason reason={engineOff ? t(`engine.${engineOff}`) : null}>
              <Button
                size="compact-sm"
                variant={model.tier === "recommended" ? "filled" : "light"}
                disabled={!!engineOff}
                onClick={() => setAsk("install")}
              >
                {model.state === "failed" ? t("retry") : t("install")}
              </Button>
            </DisabledReason>
          )}
          {busy && (
            <Button
              size="compact-sm"
              variant="default"
              loading={cancel.isPending}
              onClick={() =>
                void sure("download", { name: model.name }, () => cancel.mutate(model.id, { onError: fail }))
              }
            >
              {t("cancel")}
            </Button>
          )}
        </div>
      </div>
      {busy && (
        <div className="flex flex-col gap-1" role="status">
          <Progress
            value={progress ?? 0}
            animated={model.state === "waiting"}
            striped={model.state === "waiting"}
            color="accent"
            size="sm"
            aria-label={t("downloadProgress", { name: model.name })}
          />
          <span className="text-[11px] text-muted">
            {model.state === "waiting" && model.received === 0
              ? t(s.local.engine === "worker" ? "waitingWorker" : "waiting")
              : t("receiving", { percent: progress ?? 0, done: mb(model.received), total: size })}
          </span>
        </div>
      )}
      {model.state === "failed" && (
        <Notice role="alert">
          {t(`failed.${model.error && t.has(`failed.${model.error}`) ? model.error : "other"}`)}
        </Notice>
      )}
      {!installed && model.assessment && model.assessment.reasons.length > 0 && (
        <p className="m-0 text-xs text-muted">
          {model.assessment.reasons.map((r) => t(`reasons.${r}`)).join(" ")}
        </p>
      )}

      <FormModal opened={ask === "install"} onClose={close} title={t("installTitle", { name: model.name })}>
        <div className="flex flex-col gap-3 text-sm">
          <p className="m-0">{t("installWhat", { host })}</p>
          <dl className="m-0 grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-xs">
            <dt className="text-muted">{t("facts.size")}</dt>
            <dd className="m-0">{size}</dd>
            {model.memory_mb ? (
              <>
                <dt className="text-muted">{t("facts.memory")}</dt>
                <dd className="m-0">{mb(model.memory_mb * 2 ** 20)}</dd>
              </>
            ) : null}
            <dt className="text-muted">{t("facts.languages")}</dt>
            <dd className="m-0">{languages}</dd>
            <dt className="text-muted">{t("facts.license")}</dt>
            <dd className="m-0">{model.license}</dd>
            <dt className="text-muted">{t("facts.source")}</dt>
            <dd className="m-0 min-w-0 break-all">
              {model.source ? (
                <Anchor href={model.source} target="_blank" rel="noreferrer" size="xs">
                  {host}
                </Anchor>
              ) : (
                host
              )}
            </dd>
          </dl>
          <p className="m-0 text-xs text-muted">
            {s.local.takes_next ? t("installThenUsed") : t("installThenChoose")}
          </p>
          {rating === "not_recommended" && (
            <Notice tone="warn" role="alert">
              {t("notRecommendedWarning")}
            </Notice>
          )}
          <FormActions onCancel={close}>
            <Button
              loading={install.isPending}
              onClick={() => install.mutate(model.id, { onError: fail, onSuccess: close })}
            >
              {t("installConfirm", { size })}
            </Button>
          </FormActions>
        </div>
      </FormModal>

      <FormModal opened={ask === "use"} onClose={close} title={t("useTitle", { name: model.name })}>
        <div className="flex flex-col gap-3 text-sm">
          <p className="m-0">{t("useWhat")}</p>
          <FormActions onCancel={close}>
            <Button
              loading={save.isPending}
              onClick={() =>
                save.mutate(
                  { mode: "local", provider_id: null, model: model.id, allow_remote: s.allow_remote },
                  {
                    onError: fail,
                    onSuccess: () => {
                      close();
                      notify.saved();
                    },
                  },
                )
              }
            >
              {t("useConfirm")}
            </Button>
          </FormActions>
        </div>
      </FormModal>

      <FormModal opened={ask === "remove"} onClose={close} title={t("removeTitle", { name: model.name })}>
        <div className="flex flex-col gap-3 text-sm">
          <p className="m-0">{model.tier ? t("removeWhat") : t("removeWhatByHand")}</p>
          {model.in_use && <p className="m-0 font-medium">{t("removeInUse")}</p>}
          <FormActions onCancel={close}>
            <Button
              color="red"
              loading={remove.isPending || save.isPending}
              onClick={() => {
                const go = () => remove.mutate(model.id, { onError: fail, onSuccess: close });
                if (!model.in_use) return go();
                save.mutate(
                  { mode: "off", provider_id: null, model: null, allow_remote: s.allow_remote },
                  { onError: fail, onSuccess: go },
                );
              }}
            >
              {t(model.in_use ? "removeAndWords" : "remove")}
            </Button>
          </FormActions>
        </div>
      </FormModal>
    </li>
  );
}

type Draft = { provider_id: string | null; model: string; allow_remote: boolean };

/** A provider shared on this server turns the texts into vectors. */
function ProviderForm({ s }: { s: Settings }) {
  const t = useTranslations("settings.embeddings");
  const tc = useTranslations();
  const providers = useProviders();
  const providerName = useProviderName();
  const save = useSetEmbeddingSettings();
  const notify = useNotify();
  const errs = fieldErrors(save.error, tc);
  const mine = s.mode === "provider";
  const [draft, setDraft] = useState<Draft | null>(null);
  const d: Draft = draft ?? {
    provider_id: mine ? (s.provider_id ?? null) : null,
    model: mine ? (s.model ?? "") : "",
    allow_remote: s.allow_remote,
  };
  const shared = (providers.data ?? []).filter((p) => p.shared);
  const missing = !d.provider_id || !d.model.trim();
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(
          {
            mode: "provider",
            provider_id: d.provider_id,
            model: d.model.trim() || null,
            allow_remote: d.allow_remote,
          },
          {
            onError: notify.error,
            onSuccess: () => {
              setDraft(null);
              notify.saved();
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{shared.length > 0 ? t("providerIntro") : t("noShared")}</p>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Select
          size="xs"
          label={t("provider")}
          value={d.provider_id}
          onChange={(v) => setDraft({ ...d, provider_id: v, model: "" })}
          data={shared.map((p) => ({
            value: p.id,
            label: providerName(p),
            icon: <ProviderMark kind={p.kind} size={16} />,
          }))}
          error={errs.provider_id}
        />
        <ModelSelect
          size="xs"
          label={t("model")}
          provider={shared.find((p) => p.id === d.provider_id)}
          use="embedding"
          value={d.model}
          error={errs.model}
          onChange={(model) => setDraft({ ...d, model })}
        />
        <Switch
          className="sm:col-span-2"
          size="xs"
          color="accent"
          label={t("allowRemote")}
          description={t("allowRemoteHelp")}
          checked={d.allow_remote}
          onChange={(e) => setDraft({ ...d, allow_remote: e.currentTarget.checked })}
        />
      </div>
      <div>
        <SubmitButton
          size="compact-sm"
          disabled={missing || (mine && !draft)}
          reason={missing ? undefined : tc("common.nothingChanged")}
          loading={save.isPending}
        >
          {t("useProvider")}
        </SubmitButton>
      </div>
    </form>
  );
}

/** Search finds the words typed, and nothing more. */
function WordsOnly({ s }: { s: Settings }) {
  const t = useTranslations("settings.embeddings");
  const save = useSetEmbeddingSettings();
  const notify = useNotify();
  const chosen = s.mode === "off";
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-xs text-muted">{t("wordsIntro")}</p>
      <div>
        <DisabledReason reason={chosen ? t("wordsChosen") : null}>
          <Button
            size="compact-sm"
            variant="default"
            disabled={chosen}
            loading={save.isPending}
            onClick={() =>
              save.mutate(
                { mode: "off", provider_id: null, model: null, allow_remote: s.allow_remote },
                { onError: notify.error, onSuccess: () => notify.saved() },
              )
            }
          >
            {t("useWords")}
          </Button>
        </DisabledReason>
      </div>
    </div>
  );
}
