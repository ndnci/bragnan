"use client";

import { Button, Progress, SegmentedControl, Select, Switch, TextInput } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useEmbeddingSettings,
  useMe,
  useProviderName,
  useProviders,
  useSetEmbeddingSettings,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { InfoBadge, SubmitButton } from "../Explain";
import { Card, PanelSkeleton, useNotify } from "./ui";

type Draft = { mode: string; provider_id: string | null; model: string; allow_remote: boolean };

/** How memory search understands meaning: local model, a provider, or words only (M-004). */
export function EmbeddingsSettings() {
  const t = useTranslations("settings.embeddings");
  const tc = useTranslations();
  const me = useMe();
  const admin = !!me.data?.user.is_instance_admin;
  const settings = useEmbeddingSettings(admin);
  const providers = useProviders();
  const providerName = useProviderName();
  const save = useSetEmbeddingSettings();
  const notify = useNotify();
  const errs = fieldErrors(save.error, tc);
  const [draft, setDraft] = useState<Draft | null>(null);

  if (!me.data) return <PanelSkeleton />;
  if (!admin)
    return (
      <Card id="embeddings-title" title={t("title")} intro={t("adminOnly")}>
        <span />
      </Card>
    );
  if (!settings.data) return <PanelSkeleton />;
  const s = settings.data;
  const d: Draft = draft ?? {
    mode: s.mode,
    provider_id: s.provider_id ?? null,
    model: s.model ?? "",
    allow_remote: s.allow_remote,
  };
  const shared = (providers.data ?? []).filter((p) => p.shared);
  const pct = s.total > 0 ? Math.round((s.covered / s.total) * 100) : 100;

  return (
    <Card id="embeddings-title" title={t("title")} intro={t("intro")}>
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className="text-muted">{t("state")}</span>
        {s.state.model ? (
          <InfoBadge info={t("modelInfo")} size="sm" variant="light" color="accent">
            {s.state.model}
          </InfoBadge>
        ) : (
          <InfoBadge info={t("unavailableInfo")} size="sm" variant="light" color="gray">
            {t("unavailable")}
          </InfoBadge>
        )}
        {s.state.model && (
          <InfoBadge
            info={s.state.local ? t("localInfo") : t("remoteInfo")}
            size="sm"
            variant="outline"
            color={s.state.local ? "accent" : "yellow"}
          >
            {s.state.local ? t("local") : t("remote")}
          </InfoBadge>
        )}
        {s.state.active === s.state.model && s.state.model ? (
          <span className="text-muted">{t("active")}</span>
        ) : (
          s.state.model && <span className="text-muted">{t("switching")}</span>
        )}
      </div>
      {s.state.reason && <p className="m-0 text-xs text-muted">{s.state.reason}</p>}
      {s.state.model && (
        <div className="flex flex-col gap-1">
          <Progress value={pct} color="accent" size="sm" aria-label={t("coverage")} />
          <span className="text-[11px] text-muted">{t("covered", { done: s.covered, total: s.total })}</span>
        </div>
      )}
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          save.mutate(
            {
              mode: d.mode,
              provider_id: d.mode === "provider" ? d.provider_id : null,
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
        <SegmentedControl
          size="xs"
          value={d.mode}
          onChange={(mode) => setDraft({ ...d, mode })}
          data={[
            { value: "local", label: t("modes.local") },
            { value: "provider", label: t("modes.provider") },
            { value: "off", label: t("modes.off") },
          ]}
        />
        {d.mode === "local" && (
          <div className="flex flex-col gap-2">
            <Select
              size="xs"
              label={t("localModel")}
              placeholder="multilingual-e5-small"
              value={d.model || null}
              onChange={(v) => setDraft({ ...d, model: v ?? "" })}
              data={s.installed}
              error={errs.model}
              clearable
            />
            <p className="m-0 text-[11px] text-muted">
              {s.installed.length === 0 ? t("noneInstalled") : t("installHelp")}
            </p>
          </div>
        )}
        {d.mode === "provider" && (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Select
              size="xs"
              label={t("provider")}
              value={d.provider_id}
              onChange={(v) => setDraft({ ...d, provider_id: v })}
              data={shared.map((p) => ({ value: p.id, label: providerName(p) }))}
              error={errs.provider_id}
            />
            <TextInput
              size="xs"
              label={t("model")}
              placeholder="nomic-embed-text"
              value={d.model}
              error={errs.model}
              onChange={(e) => setDraft({ ...d, model: e.currentTarget.value })}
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
        )}
        <div>
          <SubmitButton
            size="compact-sm"
            disabled={!draft}
            reason={tc("common.nothingChanged")}
            loading={save.isPending}
          >
            {t("save")}
          </SubmitButton>
        </div>
      </form>
    </Card>
  );
}
