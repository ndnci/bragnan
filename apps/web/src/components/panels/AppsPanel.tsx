"use client";

import { apiPermission } from "@bragnan/client/answerApp";
import { Button, SegmentedControl, Textarea, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useDebouncedValue } from "@mantine/hooks";
import { IconArrowLeft, IconSearch } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAppDraft,
  useApps,
  useAppStore,
  useAppStorePage,
  useInstallFromStore,
  useRequestApp,
  useUpdateAppFlags,
  useUpdateFromStore,
  type AppStoreFilter,
  type AppStoreItem,
  type AppStorePage,
} from "@/lib/api";
import type { RouteOf } from "@/lib/routes";
import { usePanelPage } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { AppFrame } from "./apps/AppFrame";
import { AppPageView } from "./apps/AppPageView";
import { AppModal } from "./apps/AppModal";
import { DraftDetails, PublishModal } from "./apps/DraftDetails";
import { PermissionReview } from "./apps/PermissionReview";
import { StoreCard, type StoreAction } from "./apps/StoreCard";
import { localized, toolsOf, versionsBetween } from "./apps/text";
import { Empty, PanelSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

/** Something a button started that needs a confirmation first. */
type Pending =
  | { kind: "install" | "update"; item: AppStoreItem; page?: AppStorePage }
  | { kind: "request"; item: AppStoreItem }
  | { kind: "publish"; item: AppStoreItem };

/**
 * Apps (ADR-0065): one place with a card per app, whatever its state (installed, on this instance,
 * in the catalog, your draft), and the action that fits each one. A card opens the app's page.
 */
export default function AppsPanel() {
  const t = useTranslations("apps");
  const tc = useTranslations("common");
  const locale = useLocale();
  const notify = useNotify();
  const [query, setQuery] = useState("");
  const [q] = useDebouncedValue(query.trim(), 300);
  const [category, setCategory] = useState<string | null>(null);
  const at = usePanelRoute("apps");
  const go = useUi((s) => s.go);
  const focusDraft = at.draft;
  // An app is shown above the list it was opened from, which is there again once it closes.
  const item = at.app ?? focusDraft;
  const [from, setFrom] = useState<RouteOf<"apps">>({ panel: "apps" });
  if (!item && from !== at) setFrom(at);
  const { filter = "all" } = item ? from : at;
  const focus = at.open ? null : at.app;
  const running = at.open ? at.app : null;
  const setFocus = (app: string | null) => go(app ? { panel: "apps", app } : from);
  const store = useAppStore({ q, category, filter });
  const flags = useUpdateAppFlags();
  const [pending, setPending] = useState<Pending | null>(null);

  const first = store.data?.pages[0];
  const seen = new Set<string>();
  const items = (store.data?.pages ?? [])
    .flatMap((p) => p.items)
    .filter((i) => !seen.has(i.app_id) && seen.add(i.app_id));

  const act = (item: AppStoreItem, action: StoreAction, page?: AppStorePage) => {
    const name = localized(item.name, locale);
    if (action === "install" || action === "update") setPending({ kind: action, item, page });
    else if (action === "request" || action === "publish") setPending({ kind: action, item });
    else if (action === "open") go({ panel: "apps", app: item.app_id, open: true });
    else
      flags.mutate(
        { app_id: item.app_id, enabled: action === "enable" },
        {
          onSuccess: () =>
            notify.saved(t(action === "enable" ? "toast.enabled" : "toast.disabled", { name })),
          onError: notify.error,
        },
      );
  };

  usePanelPage(1, running ? `open/${running}` : filter);
  if (running) return <Running appId={running} onBack={() => setFocus(null)} />;

  const policy = first?.policy;
  const catalog = first?.catalog;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end gap-2" data-place-acts="screen">
        <TextInput
          className="min-w-0 flex-[1_1_220px]"
          aria-label={t("search")}
          placeholder={t("search")}
          leftSection={<IconSearch size={16} aria-hidden="true" />}
          value={query}
          onChange={(e) => setQuery(e.currentTarget.value)}
        />
        <Select
          className="w-full sm:w-48"
          aria-label={t("category")}
          placeholder={t("allCategories")}
          clearable
          value={category}
          onChange={setCategory}
          data={(first?.categories ?? []).map((c) => ({ value: c, label: t(`categories.${c}`) }))}
          comboboxProps={{ withinPortal: true }}
        />
        <SegmentedControl
          data-views
          value={filter}
          onChange={(v) => go({ panel: "apps", filter: v as AppStoreFilter })}
          data={[
            { value: "all", label: t("filter.all") },
            { value: "installed", label: t("filter.installed") },
            { value: "updates", label: t("filter.updates") },
          ]}
        />
      </div>

      {catalog?.error && (
        <Alert color="yellow" variant="light" title={t("catalogDown")}>
          <div className="flex flex-col items-start gap-3">
            {t("catalogDownBody")}
            <Button
              size="compact-sm"
              variant="default"
              loading={store.isRefetching}
              onClick={() => void store.refetch()}
            >
              {tc("retry")}
            </Button>
          </div>
        </Alert>
      )}
      {policy && !policy.admin && !policy.may_install && catalog?.configured && (
        <p className="m-0 text-xs text-muted">{t("membersAsk")}</p>
      )}

      {!store.data ? (
        <PanelSkeleton rows={3} />
      ) : items.length === 0 ? (
        <Empty>
          {filter === "updates"
            ? t("empty.updates")
            : filter === "installed"
              ? t("empty.installed")
              : q || category
                ? t("empty.search")
                : catalog?.configured
                  ? t("empty.all")
                  : t("empty.noCatalog")}
        </Empty>
      ) : (
        <ul
          className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2 lg:grid-cols-3"
          aria-label={t("listLabel")}
        >
          {items.map((item) => (
            <StoreCard
              key={item.app_id}
              item={item}
              onOpen={() => setFocus(item.app_id)}
              onAction={(a) => act(item, a)}
            />
          ))}
        </ul>
      )}
      {store.hasNextPage && (
        <Button
          variant="default"
          className="self-center"
          loading={store.isFetchingNextPage}
          onClick={() => void store.fetchNextPage()}
        >
          {t("more")}
        </Button>
      )}
      {catalog && !catalog.configured && items.length > 0 && filter === "all" && (
        <p className="m-0 text-center text-xs text-muted">{t("noCatalog")}</p>
      )}

      {focus && (
        <AppModal
          appId={focus}
          known={items.find((i) => i.app_id === focus)}
          catalog={catalog?.configured ?? false}
          onAction={(a, page) => act(page.item, a, page)}
          onClose={() => setFocus(null)}
        />
      )}
      {focusDraft && (
        <DraftModal id={focusDraft} catalog={catalog?.configured ?? false} onClose={() => setFocus(null)} />
      )}
      {pending && (pending.kind === "install" || pending.kind === "update") && (
        <Review pending={pending} onClose={() => setPending(null)} />
      )}
      {pending?.kind === "request" && <RequestForm item={pending.item} onClose={() => setPending(null)} />}
      {pending?.kind === "publish" && pending.item.draft_id && (
        <Publish draftId={pending.item.draft_id} item={pending.item} onClose={() => setPending(null)} />
      )}
    </div>
  );
}

/** An installed app's own interface, in the panel. */
function Running({ appId, onBack }: { appId: string; onBack: () => void }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const apps = useApps();
  const app = apps.data?.apps.find((a) => a.app_id === appId);
  const version = app?.versions.find((v) => v.checksum === app.installed?.checksum);
  const name = app ? localized(app.name, locale) : appId;
  return (
    <div className="flex flex-col gap-3">
      <Button
        variant="subtle"
        size="compact-sm"
        className="self-start"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onBack}
      >
        {t("details.back")}
      </Button>
      {!apps.data ? (
        <PanelSkeleton rows={3} />
      ) : version?.has_page ? (
        <AppPageView appId={appId} name={name} />
      ) : version?.ui_entry ? (
        <AppFrame appId={appId} checksum={version.checksum} entry={version.ui_entry} title={name} />
      ) : (
        <Empty>{t("page.gone")}</Empty>
      )}
    </div>
  );
}

/** Installing or updating shows what the app may do first; the exact list shown is what is accepted. */
function Review({
  pending,
  onClose,
}: {
  pending: { kind: "install" | "update"; item: AppStoreItem; page?: AppStorePage };
  onClose: () => void;
}) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const notify = useNotify();
  const loaded = useAppStorePage(pending.page ? null : pending.item.app_id);
  const install = useInstallFromStore();
  const update = useUpdateFromStore();
  const page = pending.page ?? loaded.data;
  const name = localized(pending.item.name, locale);
  if (!page) return null;
  const update_ = pending.kind === "update";
  const permissions = update_ ? page.new_permissions : page.permissions;
  // The version this action brings: an update, or what Install takes (the instance's copy first).
  const version = update_ ? (page.item.update ?? page.item.version) : (page.installs ?? page.item.version);
  return (
    <PermissionReview
      opened
      title={t(`review.${pending.kind}Title`, { name, version })}
      version={toolsOf(page.tool_titles)}
      permissions={permissions}
      confirmLabel={t(`review.${pending.kind}`)}
      update={
        update_
          ? {
              versions: versionsBetween(page.versions, page.item.installed, version),
              renamed: Boolean(page.item.replaced_by),
            }
          : undefined
      }
      busy={install.isPending || update.isPending}
      onConfirm={() =>
        (update_ ? update : install).mutate(
          { app_id: page.item.app_id, accepted_permissions: permissions },
          {
            onSuccess: () => {
              notify.saved(t(update_ ? "toast.updated" : "toast.installed", { name, version }));
              // The app goes on under another identifier: so does its page.
              const { route, openApp, go } = useUi.getState();
              if (page.item.replaced_by && route.panel === "apps" && route.app === page.item.app_id)
                openApp(page.item.replaced_by);
              onClose();
              // The page of an answer is there to be used, and says by itself what it still needs.
              if (!update_ && permissions.some((p) => apiPermission(p)))
                go({ panel: "apps", app: page.item.app_id, open: true });
            },
            onError: notify.error,
          },
        )
      }
      onClose={onClose}
    />
  );
}

/** A member asks the administrators for an app they may not install themselves. */
function RequestForm({ item, onClose }: { item: AppStoreItem; onClose: () => void }) {
  const t = useTranslations("apps.requestForm");
  const locale = useLocale();
  const notify = useNotify();
  const ask = useRequestApp();
  const [note, setNote] = useState("");
  const name = localized(item.name, locale);
  return (
    <FormModal opened onClose={onClose} title={t("title", { name })} size="md">
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          ask.mutate(
            { app_id: item.app_id, note: note.trim() },
            {
              onSuccess: () => {
                notify.saved(t("sent", { name }));
                onClose();
              },
              onError: notify.error,
            },
          );
        }}
      >
        <p className="m-0 text-sm">{t("intro")}</p>
        <Textarea
          data-autofocus
          label={t("note")}
          description={t("noteHint")}
          value={note}
          maxLength={500}
          autosize
          minRows={2}
          onChange={(e) => setNote(e.currentTarget.value)}
        />
        <FormActions onCancel={onClose}>
          <SubmitButton loading={ask.isPending}>{t("send")}</SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}

function Publish({ draftId, item, onClose }: { draftId: string; item: AppStoreItem; onClose: () => void }) {
  const locale = useLocale();
  const draft = useAppDraft(draftId);
  if (!draft.data) return null;
  return <PublishModal draft={draft.data} name={localized(item.name, locale)} onClose={onClose} />;
}

/** A draft opened from a notification, before it has a card (no name or id yet). */
function DraftModal({ id, catalog, onClose }: { id: string; catalog: boolean; onClose: () => void }) {
  const t = useTranslations("drafts");
  return (
    <FormModal opened onClose={onClose} title={t("modalTitle")} size={880}>
      <DraftDetails id={id} catalog={catalog} onGone={onClose} />
    </FormModal>
  );
}
