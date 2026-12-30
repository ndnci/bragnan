"use client";

import {
  ActionIcon,
  Anchor,
  Button,
  Checkbox,
  PasswordInput,
  Switch,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { Alert } from "@/components/Alert";
import { notifications } from "@mantine/notifications";
import {
  IconArrowDown,
  IconArrowUp,
  IconExternalLink,
  IconFeather,
  IconKey,
  IconPlugConnected,
  IconPlus,
  IconTrash,
} from "@tabler/icons-react";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useId, useState, type FormEvent, type ReactNode } from "react";
import { Notice } from "@/components/Notice";
import { can } from "@/lib/access";
import {
  useCreateProvider,
  useDeleteProvider,
  useMe,
  useOrderProviders,
  useProviderCatalog,
  useProviders,
  useRefreshModels,
  useStartChatgptSignIn,
  useSubscriptions,
  useUpdateProvider,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { LOCAL_USES } from "@/lib/localModels";
import { useModelEnds } from "@/lib/modelEnds";
import { modelsFor, thinks } from "@/lib/modelUses";
import { providerKind } from "@bragnan/client/providers";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { ProfileIcon } from "../ProfileSelect";
import { ProviderMark } from "../ProviderMark";
import { DisabledReason, InfoBadge, SubmitButton, Explained } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Uses } from "./localModels/Rating";
import { HidePersonalSettings } from "./HidePersonalSettings";
import { ModelChoiceAdmin } from "./ModelChoiceSettings";
import { OptionCard } from "./OptionsSettings";
import { ProfileSettings } from "./ProfileSettings";
import { ProviderLeft } from "./ProviderLeft";
import { ProviderSharing } from "./ProviderSharing";
import { Subscriptions } from "./Subscriptions";
import { PanelSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

type Provider = Schemas["ProviderDto"];
type CatalogEntry = Schemas["CatalogEntryDto"];

function notifyError(e: unknown, t: ReturnType<typeof useTranslations>) {
  notifications.show({
    message: errorMessage(e, t),
    color: "red",
    closeButtonProps: { "aria-label": t("common.close") },
  });
}

/**
 * My Bragnan → Models: your own providers, those lent to everyone (read only here) and which model
 * answers you. The setup assistant has no other step for models: an administrator also manages
 * the shared ones there.
 */
export function ModelsSettings() {
  const t = useTranslations("settings.models");
  const providers = useProviders();
  const me = useMe();
  const openSettings = useUi((s) => s.openSettings);
  const onboarding = useUi((s) => s.onboardingOpen);
  if (providers.isLoading || !me.data) return <PanelSkeleton />;
  const admin = can(me.data.role, "models");
  const all = providers.data ?? [];
  const own = all.filter((p) => !p.shared);
  const lent = all.filter((p) => p.shared);
  return (
    <div className="flex flex-col gap-5">
      <AddBar intro={t("intro")} />
      {all.length === 0 && <NoProvider>{t("empty")}</NoProvider>}
      {own.length > 0 && (
        <ProviderList title={lent.length > 0 ? t("yours") : undefined} providers={own} manage />
      )}
      {lent.length > 0 && (
        <ProviderList
          title={t("lent")}
          providers={lent}
          manage={admin && onboarding}
          // Yours come first: the default of the shared ones only counts without any.
          hideDefault={own.some((p) => p.is_default && p.enabled)}
          action={
            admin &&
            !onboarding && (
              <Button size="compact-sm" variant="subtle" onClick={() => openSettings("providers")}>
                {t("manageLent")}
              </Button>
            )
          }
        />
      )}
      <Subscriptions />
      {all.length > 0 && <ProfileSettings />}
      {all.length > 0 && <HidePersonalSettings />}
    </div>
  );
}

/** Administration → Shared models: the providers everyone here can use, with their keys. */
export function SharedModelsSettings() {
  const t = useTranslations("settings.models");
  const providers = useProviders();
  if (providers.isLoading) return <PanelSkeleton />;
  const lent = (providers.data ?? []).filter((p) => p.shared);
  return (
    <div className="flex flex-col gap-5">
      <AddBar intro={t("lentIntro")} share />
      {lent.length === 0 ? (
        <NoProvider>{t("noneLent")}</NoProvider>
      ) : (
        <ProviderList providers={lent} manage />
      )}
      <ModelChoiceAdmin />
      <OptionCard id="requests" />
      <OptionCard id="models" />
    </div>
  );
}

function NoProvider({ children }: { children: ReactNode }) {
  return (
    <p className="m-0 rounded-xl border border-dashed border-line px-4 py-3 text-sm text-muted">{children}</p>
  );
}

function ProviderList({
  title,
  providers,
  manage = false,
  hideDefault = false,
  action,
}: {
  title?: string;
  providers: Provider[];
  manage?: boolean;
  hideDefault?: boolean;
  action?: ReactNode;
}) {
  const t = useTranslations("settings.models.order");
  const catalog = useProviderCatalog();
  const titleId = useId();
  const order = useOrderProviders();
  const notify = useNotify();
  // What was asked for is shown at once, until the server says it too.
  const asked = order.isPending ? order.variables : null;
  const shown = asked ? [...providers].sort((a, b) => asked.indexOf(a.id) - asked.indexOf(b.id)) : providers;
  const ordered = manage && providers.length > 1;
  const move = (at: number, by: 1 | -1) => {
    const ids = shown.map((p) => p.id);
    [ids[at], ids[at + by]] = [ids[at + by]!, ids[at]!];
    order.mutate(ids, { onError: notify.error });
  };
  return (
    <section className="flex flex-col gap-2" aria-labelledby={title && titleId}>
      {(title || action) && (
        <div className="flex min-h-[26px] flex-wrap items-center justify-between gap-2">
          <h3 id={titleId} className="m-0 text-sm font-semibold">
            {title}
          </h3>
          {action}
        </div>
      )}
      {ordered && <p className="m-0 text-xs text-muted">{t("help")}</p>}
      <ul className="m-0 flex list-none flex-col gap-3 p-0">
        {shown.map((p, i) => (
          <ProviderCard
            key={p.id}
            provider={p}
            entry={catalog.data?.find((k) => k.kind === p.kind)}
            manage={manage}
            hideDefault={hideDefault}
            place={
              ordered && (
                <Place
                  first={i === 0}
                  last={i === shown.length - 1}
                  waits={order.isPending}
                  onMove={(by) => move(i, by)}
                />
              )
            }
          />
        ))}
      </ul>
    </section>
  );
}

/** Moves a provider up or down in the order in which they answer (ADR-0251). */
function Place({
  first,
  last,
  waits,
  onMove,
}: {
  first: boolean;
  last: boolean;
  waits: boolean;
  onMove: (by: 1 | -1) => void;
}) {
  const t = useTranslations("settings.models.order");
  const buttons = [
    { by: -1, off: first, name: t("up"), info: t("upInfo"), why: t("first"), Icon: IconArrowUp },
    { by: 1, off: last, name: t("down"), info: t("downInfo"), why: t("last"), Icon: IconArrowDown },
  ] as const;
  return (
    <span className="flex gap-1">
      {buttons.map(({ by, off, name, info, why, Icon }) => (
        <DisabledReason key={by} reason={off ? why : null} info={info}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={name}
            disabled={off || waits}
            onClick={() => onMove(by)}
          >
            <Icon size={16} aria-hidden="true" />
          </ActionIcon>
        </DisabledReason>
      ))}
    </span>
  );
}

/** What the page is about, and the button that adds a provider. */
function AddBar({ intro, share = false }: { intro: string; share?: boolean }) {
  const t = useTranslations("settings.models");
  const catalog = useProviderCatalog();
  const update = useUpdateProvider();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  // Asked for from the sphere or the composer, when no model is connected.
  const asked = useUi((s) => s.addProviderOpen);
  const setAsked = useUi((s) => s.setAddProviderOpen);
  const close = () => {
    setAdding(false);
    setAsked(false);
  };

  // The key was tested before it was saved: its first model that answers does until another is chosen.
  const added = (p: Provider) => {
    close();
    notify.saved();
    const first = modelsFor(p, "chat")[0];
    if (!p.default_model && first && thinks(catalog.data?.find((c) => c.kind === p.kind))) {
      update.mutate({ id: p.id, body: { default_model: first } }, { onError: notify.error });
    }
  };

  return (
    <div className="flex flex-wrap items-start justify-between gap-3">
      <p className="m-0 min-w-0 flex-1 basis-64 text-sm text-muted">{intro}</p>
      <Button
        size="xs"
        leftSection={<IconPlus size={14} aria-hidden="true" />}
        onClick={() => setAdding(true)}
      >
        {t("add")}
      </Button>
      <FormModal opened={adding || asked} onClose={close} title={t("add")}>
        <AddProvider catalog={catalog.data ?? []} share={share} onAdded={added} onCancel={close} />
      </FormModal>
    </div>
  );
}

const CAPABILITY_KEYS = [
  "tools",
  "vision",
  "embeddings",
  "transcription",
  "speech",
  "image",
  "video",
  "music",
  "sound",
] as const;

/** What a provider kind offers beyond chat, as small labels. */
function CapabilityList({ entry }: { entry?: CatalogEntry }) {
  const t = useTranslations("settings.models.caps");
  if (!entry) return null;
  const offered = CAPABILITY_KEYS.filter((k) => entry.capabilities[k]);
  if (offered.length === 0) return null;
  return (
    <ul className="m-0 mt-2 flex list-none flex-wrap gap-1.5 p-0" aria-label={t("title")}>
      {offered.map((k) => (
        <li key={k} className="rounded-md bg-surface-2 px-1.5 py-0.5 text-[11px] text-muted">
          {t(k)}
        </li>
      ))}
    </ul>
  );
}

const NOTICES = ["token_pass", "opencode_zen", "opencode_go"] as const;

/** What the service asks of those who use it, before a key is made there. */
function ServiceNotice({ entry, shared }: { entry: CatalogEntry; shared: boolean }) {
  const t = useTranslations("settings.models.notice");
  const notice = NOTICES.find((n) => n === entry.notice);
  if (!notice) return null;
  return (
    <div role="note" className="rounded-xl border border-line bg-surface-2/60 px-3 py-2.5 text-[13px]">
      <p className="m-0">{t(notice)}</p>
      {shared && notice !== "opencode_zen" && (
        <Notice tone="warn" className="mt-2">
          {t(`${notice}_shared`)}
        </Notice>
      )}
    </div>
  );
}

/** What the models installed on this server are for. */
function InstalledUses({ provider: p }: { provider: Provider }) {
  const uses = new Set(p.models.flatMap((m) => m.uses ?? []));
  return (
    <div className="mt-2">
      <Uses uses={LOCAL_USES.filter((u) => uses.has(u))} />
    </div>
  );
}

/** The provider made of the models of this server (ADR-0087): they are managed on their own screen. */
function ThisServer({
  provider: p,
  manage,
  options,
  patch,
}: {
  provider: Provider;
  manage: boolean;
  options: { value: string; label: string }[];
  patch: (body: { default_model?: string; is_default?: boolean }) => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.models");
  const tl = useTranslations("settings.localModels");
  const openSettings = useUi((s) => s.openSettings);
  if (!manage)
    return (
      <p className="m-0 mt-2 text-xs text-muted">
        {[t("readOnly"), p.default_model].filter(Boolean).join(" · ")}
      </p>
    );
  return (
    <div className="mt-3 flex flex-col gap-3">
      <p className="m-0 text-xs text-muted">{tl("providerHelp", { count: p.models.length })}</p>
      {options.length > 0 && (
        <Select
          label={t("model")}
          data={options}
          value={p.default_model ?? null}
          allowDeselect={false}
          onChange={(v) => v && patch({ default_model: v })}
        />
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button size="compact-sm" variant="light" onClick={() => openSettings("localModels")}>
          {tl("manage")}
        </Button>
        {p.default_model && !p.is_default && (
          <Explained info={tips("model.makeDefault")}>
            <Button size="compact-sm" variant="subtle" onClick={() => patch({ is_default: true })}>
              {t("makeDefault")}
            </Button>
          </Explained>
        )}
      </div>
    </div>
  );
}

/** The services of the list, by what they are; the families keep this order. */
const GROUPS = ["lab", "gateway", "host", "studio", "own"] as const;

function ProviderCard({
  provider: p,
  entry,
  manage,
  hideDefault,
  place,
}: {
  provider: Provider;
  entry?: CatalogEntry;
  /** Shows its controls; a shared provider has them in Administration. */
  manage: boolean;
  hideDefault: boolean;
  /** Its buttons to go up and down in the list. */
  place?: ReactNode;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("settings.models");
  const tAll = useTranslations();
  const ends = useModelEnds();
  const update = useUpdateProvider();
  const refresh = useRefreshModels();
  const remove = useDeleteProvider();
  const me = useMe();
  const isAdmin = can(me.data?.role, "models");
  const sure = useSure();
  const [replacing, setReplacing] = useState(false);
  const name = p.built_in ? tAll("settings.localModels.provider") : p.label;
  const kind = p.built_in ? null : providerKind(p, entry && [entry]);
  // A service that only creates images, videos or sounds answers no message: it has no default.
  const answers = thinks(entry);
  const modelOptions = modelsFor(p, "chat").map((id) => {
    const listed = p.models.find((m) => m.id === id);
    const named = listed?.display_name;
    return { value: id, label: named ? `${named} (${id})` : id, hint: ends(listed?.ends)?.text };
  });
  const ending = ends(p.models.find((m) => m.id === p.default_model)?.ends);

  const patch = (body: Parameters<typeof update.mutate>[0]["body"]) =>
    update.mutate({ id: p.id, body }, { onError: (e) => notifyError(e, tAll) });

  return (
    <li className="rounded-2xl border border-line bg-surface-2/50 p-4" aria-label={name}>
      <div className="flex flex-wrap items-center gap-2">
        <ProviderMark kind={p.kind} size={20} />
        <h4 className="m-0 text-[15px] font-semibold">{name}</h4>
        {kind && <span className="text-xs text-muted">{kind}</span>}
        {p.is_default && !hideDefault && (
          <InfoBadge info={t("defaultInfo")} variant="light" color="accent">
            {t("default")}
          </InfoBadge>
        )}
        {p.managed ? (
          <InfoBadge info={t("managed")} variant="outline" color="accent">
            {t("managedBadge")}
          </InfoBadge>
        ) : (
          p.shared && (
            <InfoBadge info={t("sharedInfo")} variant="outline" color="gray">
              {t("sharedBadge")}
            </InfoBadge>
          )
        )}
        {entry?.local && (
          <InfoBadge info={t("localInfo")} variant="outline" color="teal">
            {t("local")}
          </InfoBadge>
        )}
        {p.mask_personal && (
          <InfoBadge info={tAll("hidePersonal.serviceHint")} variant="outline" color="teal">
            {tAll("hidePersonal.badge")}
          </InfoBadge>
        )}
        <span className="ms-auto flex items-center gap-2 text-xs text-muted">
          {!p.managed &&
            !p.built_in &&
            manage &&
            (p.connection
              ? p.connection.account && t("subs.card.account", { email: p.connection.account })
              : p.has_key
                ? t("keyHint", { hint: p.key_hint ?? "" })
                : entry?.requires_key
                  ? t("noKey")
                  : null)}
          {place}
        </span>
      </div>
      {p.base_url && !p.managed && manage && (
        <p className="m-0 mt-1 break-all text-xs text-muted">{p.base_url}</p>
      )}
      {p.built_in ? <InstalledUses provider={p} /> : <CapabilityList entry={entry} />}
      {entry?.says_left && manage && p.has_key && p.enabled && !p.managed && (isAdmin || !p.shared) && (
        <ProviderLeft id={p.id} pass={entry.notice === "token_pass"} />
      )}

      {p.built_in ? (
        <ThisServer provider={p} manage={manage && isAdmin} options={modelOptions} patch={patch} />
      ) : p.managed ? (
        <div className="mt-2 flex flex-wrap items-center gap-3">
          <p className="m-0 text-xs text-muted">
            {t("managed")} {!p.profile_models && p.default_model && `· ${p.default_model}`}
          </p>
          {p.profile_models && (
            <dl className="m-0 flex w-full flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
              {(
                [
                  ["economical", tAll("settings.profiles.names.economical")],
                  ["balanced", tAll("settings.profiles.names.balanced")],
                  ["performance", tAll("settings.profiles.names.performance")],
                  ["light", tAll("settings.profiles.light.label")],
                ] as const
              ).map(
                ([key, label]) =>
                  p.profile_models?.[key] && (
                    <div key={key} className="flex items-center gap-1">
                      {key === "light" ? (
                        <IconFeather size={14} stroke={1.8} className="shrink-0" aria-hidden="true" />
                      ) : (
                        <ProfileIcon profile={key} size={14} />
                      )}
                      <dt>{label}:</dt>
                      <dd className="m-0 break-all">{p.profile_models[key]}</dd>
                    </div>
                  ),
              )}
            </dl>
          )}
          {isAdmin && manage && !p.is_default && (
            <Explained info={tips("model.makeDefault")}>
              <Button size="compact-sm" variant="subtle" onClick={() => patch({ is_default: true })}>
                {t("makeDefault")}
              </Button>
            </Explained>
          )}
          {isAdmin && manage && (
            <HidesPersonal provider={p} onChange={(on) => patch({ mask_personal: on })} />
          )}
        </div>
      ) : !p.editable || !manage ? (
        (!p.editable || p.default_model) && (
          <p className="m-0 mt-2 text-xs text-muted">
            {[!p.editable && t("readOnly"), p.default_model].filter(Boolean).join(" · ")}
          </p>
        )
      ) : (
        <div className="mt-3 flex flex-col gap-3">
          {ending && ending.when !== "later" && (
            <Alert color="yellow" title={t(ending.when === "over" ? "overTitle" : "endingTitle")}>
              {t(ending.when === "over" ? "over" : "ending", {
                model: p.default_model ?? "",
                date: ending.date,
              })}
            </Alert>
          )}
          <div className="flex flex-wrap items-end gap-2">
            {answers ? (
              <DisabledReason
                className="min-w-[240px] flex-1"
                reason={modelOptions.length === 0 ? t("noModels") : null}
              >
                <Select
                  label={t("model")}
                  placeholder={modelOptions.length ? t("modelPlaceholder") : t("noModels")}
                  data={modelOptions}
                  value={p.default_model ?? null}
                  disabled={modelOptions.length === 0}
                  onChange={(v) => v && patch({ default_model: v })}
                />
              </DisabledReason>
            ) : (
              <p className="m-0 min-w-[240px] flex-1 text-xs text-muted">{t("onlyCreates")}</p>
            )}
            <Explained info={tips("model.test")}>
              <Button
                variant="default"
                leftSection={<IconPlugConnected size={16} />}
                loading={refresh.isPending}
                onClick={() =>
                  refresh.mutate(p.id, {
                    onSuccess: (models) => {
                      notifications.show({
                        message: t("testOk", { count: models.length }),
                        color: "accent",
                        closeButtonProps: { "aria-label": tAll("common.close") },
                      });
                      const first = modelsFor({ models }, "chat")[0];
                      if (answers && !p.default_model && first) patch({ default_model: first });
                    },
                    onError: (e) => notifyError(e, tAll),
                  })
                }
              >
                {t("test")}
              </Button>
            </Explained>
          </div>
          {p.kind === "chatgpt" && <PlanStatus provider={p} />}
          <div className="flex flex-wrap items-center gap-3">
            <Switch
              label={t("enabled")}
              checked={p.enabled}
              onChange={(e) => patch({ enabled: e.currentTarget.checked })}
            />
            <HidesPersonal provider={p} onChange={(on) => patch({ mask_personal: on })} />
            {p.kind === "openrouter" && (
              <NamesApp on={p.names_app} onChange={(on) => patch({ names_app: on })} />
            )}
            {isAdmin && !p.connection && <ProviderSharing provider={p} notice={entry?.notice} />}
            {answers && !p.is_default && (
              <Explained info={tips("model.makeDefault")}>
                <Button size="compact-sm" variant="subtle" onClick={() => patch({ is_default: true })}>
                  {t("makeDefault")}
                </Button>
              </Explained>
            )}
            {entry && takesKey(entry) && !p.connection && (
              <Explained info={tips(p.has_key ? "model.replaceKey" : "model.addKey")}>
                <Button
                  size="compact-sm"
                  variant="subtle"
                  leftSection={<IconKey size={14} aria-hidden="true" />}
                  onClick={() => setReplacing(true)}
                >
                  {t(p.has_key ? "replaceKey" : "addKey")}
                </Button>
              </Explained>
            )}
            <Button
              ml="auto"
              size="compact-sm"
              variant="subtle"
              color="red"
              leftSection={<IconTrash size={14} />}
              loading={remove.isPending}
              onClick={() =>
                void sure(p.connection ? "planSignIn" : "modelService", { name: p.label }, () =>
                  remove.mutate(p.id, { onError: (e) => notifyError(e, tAll) }),
                )
              }
            >
              {t(p.connection ? "subs.card.disconnect" : "delete")}
            </Button>
          </div>
          <FormModal
            opened={replacing}
            onClose={() => setReplacing(false)}
            title={`${t("replaceKey")} · ${p.label}`}
            size="md"
          >
            <ReplaceKey id={p.id} onDone={() => setReplacing(false)} />
          </FormModal>
        </div>
      )}
    </li>
  );
}

/** Whether personal data is taken out of what this service receives (ADR-0197). */
function HidesPersonal({ provider: p, onChange }: { provider: Provider; onChange: (on: boolean) => void }) {
  const t = useTranslations("hidePersonal");
  return (
    <Tooltip label={t("serviceHint")} multiline w={300} events={{ hover: true, focus: true, touch: true }}>
      <Switch
        label={t("service")}
        checked={p.mask_personal}
        onChange={(e) => onChange(e.currentTarget.checked)}
      />
    </Tooltip>
  );
}

/** Whether OpenRouter is told that its requests come from Bragnan (ADR-0240), and what exactly it is told. */
function NamesApp({
  on,
  onChange,
  explained = false,
}: {
  on: boolean;
  onChange: (on: boolean) => void;
  /** The explanation under the switch, where the service is added; on its card, in a tooltip. */
  explained?: boolean;
}) {
  const t = useTranslations("namesApp");
  const control = (
    <Switch
      label={t("label")}
      description={explained ? t("about") : undefined}
      checked={on}
      onChange={(e) => onChange(e.currentTarget.checked)}
    />
  );
  if (explained) return control;
  return (
    <Tooltip label={t("about")} multiline w={320} events={{ hover: true, focus: true, touch: true }}>
      {control}
    </Tooltip>
  );
}

/**
 * A provider that answers with a ChatGPT plan: where its usage is seen, and a new sign-in when
 * OpenAI no longer accepts the last one.
 */
function PlanStatus({ provider: p }: { provider: Provider }) {
  const t = useTranslations("settings.models.subs");
  const subs = useSubscriptions();
  const start = useStartChatgptSignIn();
  const notify = useNotify();
  const account = subs.data?.chatgpt.accounts.find((a) => a.email && a.email === p.connection?.account);
  const lost = p.connection && p.connection.status !== "active";
  return (
    <div className="-mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
      {lost ? (
        <Notice role="status" className="flex-1 basis-64">
          {t("card.signInAgainWhy")}
        </Notice>
      ) : (
        <p className="m-0 text-muted">{t("card.using")}</p>
      )}
      {lost && (
        <Button
          size="compact-sm"
          variant="light"
          loading={start.isPending}
          onClick={() =>
            start.mutate(account?.id ?? null, {
              onSuccess: (r) => window.location.assign(r.url),
              onError: notify.error,
            })
          }
        >
          {t("card.signInAgain")}
        </Button>
      )}
      {subs.data && (
        <Anchor
          href={subs.data.chatgpt.usage_url}
          target="_blank"
          rel="noopener noreferrer"
          size="xs"
          className="inline-flex items-center gap-1"
        >
          {t("card.manageUsage")}
          <IconExternalLink size={12} aria-hidden="true" />
        </Anchor>
      )}
    </div>
  );
}

function ReplaceKey({ id, onDone }: { id: string; onDone: () => void }) {
  const t = useTranslations("settings.models");
  const tAll = useTranslations();
  const update = useUpdateProvider();
  const notify = useNotify();
  const [key, setKey] = useState("");
  const errors = fieldErrors(update.error, tAll);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("replaceKey")}
      onSubmit={(e) => {
        e.preventDefault();
        update.mutate(
          { id, body: { api_key: key.trim() } },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <PasswordInput
        data-autofocus
        label={t("apiKey")}
        required
        autoComplete="off"
        value={key}
        onChange={(e) => setKey(e.currentTarget.value)}
        error={errors.api_key}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!key.trim()} loading={update.isPending}>
          {t("saveKey")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Whether a key can be given: a service always wants one, a server of one's own sometimes does. */
const takesKey = (entry: CatalogEntry) => entry.requires_key || entry.custom_base_url;

/** Codes of the field errors in `err`, as the server sent them. */
function fieldCodes(err: unknown): string[] {
  return err instanceof ApiError ? err.fields.map((f) => f.code) : [];
}

function AddProvider({
  catalog,
  share,
  onAdded,
  onCancel,
}: {
  catalog: CatalogEntry[];
  /** From Administration: what is added there is for everyone. */
  share: boolean;
  onAdded: (p: Provider) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("settings.models");
  const tAll = useTranslations();
  const me = useMe();
  const create = useCreateProvider();
  const [kind, setKind] = useState<string | null>(null);
  const [label, setLabel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [shared, setShared] = useState(share);
  const [allowPrivate, setAllowPrivate] = useState(false);
  const [namesApp, setNamesApp] = useState(true);
  const entry = catalog.find((c) => c.kind === kind);
  const isAdmin = can(me.data?.role, "models");
  const errors = fieldErrors(create.error, tAll);
  // A server of one's own may be switched off for now: it can be saved without an answer.
  const ownServer = Boolean(entry && !entry.requires_key && entry.kind !== "fake");
  const offerAnyway = ownServer && fieldCodes(create.error).includes("provider_unreachable");

  const save = (skipTest: boolean) => {
    if (!entry) return;
    create.mutate(
      {
        kind: entry.kind,
        label: label.trim() || undefined,
        api_key: apiKey.trim() || undefined,
        base_url: entry.custom_base_url && baseUrl.trim() ? baseUrl.trim() : undefined,
        shared,
        allow_private: shared && allowPrivate,
        names_app: entry.kind === "openrouter" ? namesApp : undefined,
        skip_test: skipTest,
      },
      { onSuccess: onAdded },
    );
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save(false);
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-3" aria-label={t("add")}>
      <SetupSteps entry={entry} />
      {catalog.some((c) => c.unavailable === "dev_vm_only") && (
        <p className="m-0 text-sm text-muted">{t("devVmOnly")}</p>
      )}
      <Select
        label={t("provider")}
        placeholder={t("providerPlaceholder")}
        data={GROUPS.map((group) => ({
          group: t(`groups.${group}`),
          items: catalog
            .filter((c) => c.group === group && !c.built_in)
            .map((c) => ({
              value: c.kind,
              label: c.unavailable === "dev_vm_only" ? `${c.label} (${t("devVmOnlyShort")})` : c.label,
              disabled: Boolean(c.unavailable),
              icon: <ProviderMark kind={c.kind} />,
            })),
        }))}
        value={kind}
        onChange={(v) => {
          setKind(v);
          create.reset();
          setAllowPrivate(Boolean(catalog.find((c) => c.kind === v)?.local) && isAdmin);
          setShared(share || (Boolean(catalog.find((c) => c.kind === v)?.local) && isAdmin));
        }}
        error={errors.kind}
        allowDeselect={false}
      />
      {entry && (
        <>
          <CapabilityList entry={entry} />
          <ServiceNotice entry={entry} shared={shared} />
          <TextInput
            label={t("label")}
            placeholder={entry.label}
            value={label}
            onChange={(e) => setLabel(e.currentTarget.value)}
            error={errors.label}
          />
          {entry.custom_base_url && (
            <TextInput
              label={t("baseUrl")}
              description={t("baseUrlHelp")}
              placeholder={entry.default_base_url ?? "https://"}
              required={!entry.default_base_url}
              value={baseUrl}
              onChange={(e) => setBaseUrl(e.currentTarget.value)}
              error={errors.base_url}
            />
          )}
          {takesKey(entry) && (
            <PasswordInput
              label={t("apiKey")}
              description={
                entry.key_url ? (
                  <Anchor href={entry.key_url} target="_blank" rel="noreferrer" size="xs">
                    {t("guide.keyLink", { provider: entry.label })}
                    <IconExternalLink size={12} aria-hidden="true" className="ms-1 inline align-[-1px]" />
                  </Anchor>
                ) : (
                  !entry.requires_key && t("apiKeyOwn")
                )
              }
              required={entry.requires_key}
              autoComplete="off"
              value={apiKey}
              onChange={(e) => setApiKey(e.currentTarget.value)}
              error={errors.api_key}
            />
          )}

          {entry.kind === "openrouter" && <NamesApp explained on={namesApp} onChange={setNamesApp} />}
          {isAdmin ? (
            <>
              {!share && (
                <Checkbox
                  label={t("shared")}
                  checked={shared}
                  onChange={(e) => setShared(e.currentTarget.checked)}
                />
              )}
              {shared && entry.custom_base_url && (
                <Checkbox
                  label={t("allowPrivate")}
                  description={t("allowPrivateHelp")}
                  checked={allowPrivate}
                  onChange={(e) => setAllowPrivate(e.currentTarget.checked)}
                />
              )}
            </>
          ) : (
            <p className="m-0 text-xs text-muted">{t("sharedHelp")}</p>
          )}
          {create.error && !Object.keys(errors).length && (
            <Notice role="alert">{errorMessage(create.error, tAll)}</Notice>
          )}
          {offerAnyway && <p className="m-0 text-xs text-muted">{t("guide.anywayHelp")}</p>}
        </>
      )}
      <FormActions onCancel={onCancel}>
        {offerAnyway && (
          <Button variant="default" onClick={() => save(true)} loading={create.isPending}>
            {t("guide.anyway")}
          </Button>
        )}
        <SubmitButton disabled={!entry} loading={create.isPending}>
          {t("guide.testAndSave")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Three steps above the form: what to choose, where to get a key, and that it is checked first. */
function SetupSteps({ entry }: { entry?: CatalogEntry }) {
  const t = useTranslations("settings.models.guide");
  const key = !entry ? "key" : entry.kind === "fake" ? "keyOffline" : entry.requires_key ? "key" : "keyOwn";
  const steps = [t("choose"), t(key), t("check")];
  return (
    <ol className="m-0 flex list-none flex-col gap-1.5 rounded-xl border border-line bg-surface-2/60 p-3 text-[13px]">
      {steps.map((step, i) => (
        <li key={i} className="flex items-start gap-2.5">
          <span
            aria-hidden="true"
            className="grid h-5 w-5 shrink-0 place-items-center rounded-full bg-accent/15 text-[11px] font-semibold text-accent"
          >
            {i + 1}
          </span>
          <span className="pt-px">{step}</span>
        </li>
      ))}
    </ol>
  );
}
