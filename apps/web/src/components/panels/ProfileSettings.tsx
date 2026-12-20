"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconArrowDown, IconArrowUp, IconPlus, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import {
  useModelProfiles,
  useProviderCatalog,
  useProviderName,
  useProviders,
  useSetModelProfile,
  useSetModelRoutes,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { ProviderMark } from "../ProviderMark";
import { DisabledReason } from "../Explain";
import { PanelSkeleton } from "./ui";
import { Select } from "../Select";

const PROFILES = ["economical", "balanced", "performance", "local_private"] as const;
const MAX_MODELS = 5;

type Row = { provider_id: string | null; model: string };
type Draft = { profile: string; rows: Row[]; light: Row | null };
type Provider = {
  id: string;
  label: string;
  models?: { id: string }[] | null;
  default_model?: string | null;
};

function modelsOf(prov: Provider | undefined) {
  return [
    ...new Set([
      ...(prov?.models ?? []).map((m) => m.id),
      ...(prov?.default_model ? [prov.default_model] : []),
    ]),
  ].map((id) => ({ value: id, label: id }));
}

/**
 * How the agent picks a model: a profile, and for that profile an ordered list (the first model,
 * then explicit fallbacks). Private mode lists local providers only.
 */
export function ProfileSettings() {
  const t = useTranslations("settings.profiles");
  const tc = useTranslations();
  const profiles = useModelProfiles();
  const providers = useProviders();
  const catalog = useProviderCatalog();
  const providerName = useProviderName();
  const setProfile = useSetModelProfile();
  const setRoutes = useSetModelRoutes();
  const [editing, setEditing] = useState<string | null>(null);
  // Unsaved edits, for one profile; the saved order shows otherwise.
  const [draft, setDraft] = useState<Draft | null>(null);

  const profile = editing ?? profiles.data?.effective ?? "balanced";
  const saved = useMemo(() => {
    const own = (profiles.data?.routes ?? []).filter((r) => r.profile === profile && !r.workspace_id);
    const light = own.find((r) => r.light);
    return {
      rows: own
        .filter((r) => !r.light)
        .sort((a, b) => a.position - b.position)
        .map((r) => ({ provider_id: r.provider_id, model: r.model })),
      light: light ? { provider_id: light.provider_id, model: light.model } : null,
    };
  }, [profiles.data, profile]);
  const current = draft?.profile === profile ? draft : { profile, ...saved };
  const rows = current.rows;
  const light = current.light;
  const setRows = (f: (r: Row[]) => Row[]) => setDraft({ ...current, rows: f(rows) });
  const setLight = (l: Row | null) => setDraft({ ...current, light: l });

  if (!profiles.data || !providers.data || !catalog.data) return <PanelSkeleton />;

  const isLocal = (id: string | null) => {
    const p = providers.data.find((x) => x.id === id);
    return !!p && (p.allow_private || !!catalog.data.find((c) => c.kind === p.kind)?.local);
  };
  const usable = providers.data.filter((p) => p.enabled && (profile !== "local_private" || isLocal(p.id)));
  const dirty = JSON.stringify({ rows, light }) !== JSON.stringify(saved);
  const filled = (r: Row) => !!r.provider_id && !!r.model.trim();
  const complete = rows.every(filled) && (!light || (filled(light) && rows.length > 0));
  const onError = (e: unknown) =>
    notifications.show({
      message: errorMessage(e, tc),
      color: "red",
      closeButtonProps: { "aria-label": tc("common.close") },
    });
  const move = (i: number, d: -1 | 1) =>
    setRows((r) => {
      const next = [...r];
      const [a, b] = [next[i], next[i + d]];
      if (a && b) [next[i], next[i + d]] = [b, a];
      return next;
    });

  return (
    <section
      className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4"
      aria-labelledby="profile-title"
    >
      <div>
        <h3 id="profile-title" className="m-0 text-[15px] font-semibold">
          {t("title")}
        </h3>
        <p className="m-0 mt-1 text-xs text-muted">{t("intro")}</p>
      </div>
      <Select
        label={t("profile")}
        value={profiles.data.profile ?? "inherit"}
        allowDeselect={false}
        disabled={setProfile.isPending}
        onChange={(v) => {
          setEditing(null);
          setProfile.mutate(v === "inherit" ? null : v, { onError });
        }}
        data={[
          { value: "inherit", label: t("inherit", { profile: t(`names.${profiles.data.effective}`) }) },
          ...PROFILES.map((p) => ({ value: p, label: t(`names.${p}`) })),
        ]}
        description={t(`help.${profiles.data.effective}`)}
      />
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <p className="m-0 text-sm font-medium">{t("modelsFor")}</p>
          <Select
            size="xs"
            w={190}
            aria-label={t("modelsFor")}
            value={profile}
            allowDeselect={false}
            onChange={(v) => setEditing(v)}
            data={PROFILES.map((p) => ({ value: p, label: t(`names.${p}`) }))}
          />
        </div>
        {rows.length === 0 ? (
          <p className="m-0 rounded-xl border border-dashed border-line px-3 py-2 text-xs text-muted">
            {profile === "local_private" ? t("noneLocal") : t("none")}
          </p>
        ) : (
          <ol className="m-0 flex list-none flex-col gap-2 p-0">
            {rows.map((r, i) => {
              const models = modelsOf(providers.data.find((p) => p.id === r.provider_id));
              return (
                <li key={i} className="flex flex-wrap items-center gap-2" data-testid={`route-${i}`}>
                  <span className="w-20 shrink-0 text-xs text-muted">
                    {i === 0 ? t("primary") : t("fallback", { n: i })}
                  </span>
                  <Select
                    className="min-w-[160px] flex-1"
                    size="xs"
                    aria-label={t("provider", { n: i + 1 })}
                    placeholder={t("chooseProvider")}
                    value={r.provider_id}
                    data={usable.map((p) => ({
                      value: p.id,
                      label: providerName(p),
                      icon: <ProviderMark kind={p.kind} size={16} />,
                    }))}
                    onChange={(v) =>
                      setRows((all) => all.map((x, j) => (j === i ? { provider_id: v, model: "" } : x)))
                    }
                  />
                  <Select
                    creatable
                    allowDeselect={false}
                    className="min-w-[160px] flex-1"
                    size="xs"
                    aria-label={t("model", { n: i + 1 })}
                    placeholder={t("chooseModel")}
                    value={r.model || null}
                    data={models}
                    onChange={(v) =>
                      setRows((all) => all.map((x, j) => (j === i ? { ...x, model: v ?? "" } : x)))
                    }
                  />
                  <div className="flex w-[92px] shrink-0 justify-end gap-1">
                    <DisabledReason reason={i === 0 ? t("firstAlready") : null}>
                      <ActionIcon
                        variant="subtle"
                        color="gray"
                        aria-label={t("moveUp")}
                        disabled={i === 0}
                        onClick={() => move(i, -1)}
                      >
                        <IconArrowUp size={16} />
                      </ActionIcon>
                    </DisabledReason>
                    <DisabledReason reason={i === rows.length - 1 ? t("lastAlready") : null}>
                      <ActionIcon
                        variant="subtle"
                        color="gray"
                        aria-label={t("moveDown")}
                        disabled={i === rows.length - 1}
                        onClick={() => move(i, 1)}
                      >
                        <IconArrowDown size={16} />
                      </ActionIcon>
                    </DisabledReason>
                    <Tooltip label={t("remove")}>
                      <ActionIcon
                        variant="subtle"
                        color="gray"
                        aria-label={t("remove")}
                        onClick={() => setRows((all) => all.filter((_, j) => j !== i))}
                      >
                        <IconX size={16} />
                      </ActionIcon>
                    </Tooltip>
                  </div>
                </li>
              );
            })}
          </ol>
        )}
        <p className="m-0 text-[11px] text-muted">{t("fallbackHelp")}</p>
        <div>
          <DisabledReason
            reason={
              usable.length === 0
                ? t("noUsable")
                : rows.length >= MAX_MODELS
                  ? t("maxModels", { count: MAX_MODELS })
                  : null
            }
          >
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconPlus size={14} />}
              disabled={rows.length >= MAX_MODELS || usable.length === 0}
              onClick={() => setRows((r) => [...r, { provider_id: null, model: "" }])}
            >
              {rows.length === 0 ? t("addModel") : t("addFallback")}
            </Button>
          </DisabledReason>
        </div>
        <div className="flex flex-col gap-2 border-t border-line pt-3" data-testid="route-light">
          <p className="m-0 text-sm font-medium">{t("light.title")}</p>
          {light ? (
            <div className="flex flex-wrap items-center gap-2">
              <span className="w-20 shrink-0 text-xs text-muted">{t("light.label")}</span>
              <Select
                className="min-w-[160px] flex-1"
                size="xs"
                aria-label={t("light.provider")}
                placeholder={t("chooseProvider")}
                value={light.provider_id}
                data={usable.map((p) => ({
                  value: p.id,
                  label: providerName(p),
                  icon: <ProviderMark kind={p.kind} size={16} />,
                }))}
                onChange={(v) => setLight({ provider_id: v, model: "" })}
              />
              <Select
                creatable
                allowDeselect={false}
                className="min-w-[160px] flex-1"
                size="xs"
                aria-label={t("light.model")}
                placeholder={t("chooseModel")}
                value={light.model || null}
                data={modelsOf(providers.data.find((p) => p.id === light.provider_id))}
                onChange={(v) => setLight({ ...light, model: v ?? "" })}
              />
              <div className="flex w-[92px] shrink-0 justify-end">
                <Tooltip label={t("light.remove")}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    aria-label={t("light.remove")}
                    onClick={() => setLight(null)}
                  >
                    <IconX size={16} />
                  </ActionIcon>
                </Tooltip>
              </div>
            </div>
          ) : (
            <div>
              <DisabledReason
                reason={usable.length === 0 ? t("noUsable") : rows.length === 0 ? t("lightNeeds") : null}
              >
                <Button
                  size="compact-sm"
                  variant="default"
                  leftSection={<IconPlus size={14} />}
                  disabled={rows.length === 0 || usable.length === 0}
                  onClick={() => setLight({ provider_id: null, model: "" })}
                >
                  {t("light.add")}
                </Button>
              </DisabledReason>
            </div>
          )}
          <p className="m-0 text-[11px] text-muted">{t("light.help")}</p>
        </div>
        <div className="flex justify-end">
          <DisabledReason reason={!dirty ? tc("common.nothingChanged") : !complete ? t("incomplete") : null}>
            <Button
              size="compact-sm"
              disabled={!dirty || !complete}
              loading={setRoutes.isPending}
              onClick={() => {
                // What was sent: an edit made while it saves is kept, not wiped by its success.
                const sent = draft;
                setRoutes.mutate(
                  {
                    profile,
                    models: rows.map((r) => ({ provider_id: r.provider_id ?? "", model: r.model.trim() })),
                    light: light ? { provider_id: light.provider_id ?? "", model: light.model.trim() } : null,
                  },
                  {
                    onError,
                    onSuccess: () => {
                      setDraft((d) => (d === sent ? null : d));
                      notifications.show({
                        message: tc("common.saved"),
                        color: "accent",
                        closeButtonProps: { "aria-label": tc("common.close") },
                      });
                    },
                  },
                );
              }}
            >
              {t("save")}
            </Button>
          </DisabledReason>
        </div>
      </div>
    </section>
  );
}
