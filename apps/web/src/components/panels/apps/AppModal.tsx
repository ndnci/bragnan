"use client";

import { Anchor, Button, Modal, Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useMediaQuery } from "@mantine/hooks";
import {
  IconExternalLink,
  IconHistory,
  IconInfoCircle,
  IconMessageQuestion,
  IconPencil,
  IconPhoto,
  IconSettings,
  IconShieldCheck,
} from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { useScrollMemoryAround } from "@/lib/scrollMemory";
import {
  useApps,
  useAppStorePage,
  useDeclineAppRequests,
  type AppStoreItem,
  type AppStorePage,
} from "@/lib/api";
import { useSure } from "@/lib/useSure";
import { Markdown } from "@/components/Markdown";
import { useHoldsEscape } from "../../FormModal";
import { InfoBadge, WordBadge } from "../../Explain";
import { LicenseBadge } from "../../LicenseSelect";
import { SideTabs } from "../../SideTabs";
import { Empty, useNotify } from "../ui";
import { AppVersions } from "./AppAdmin";
import { AppSettings, AppTools } from "./AppSettings";
import { AppSetup } from "./AppPageView";
import { DraftDetails } from "./DraftDetails";
import { PublicAppButton } from "./PublicApp";
import { StoreActions, StoreBadges, StoreIcon, type StoreAction } from "./StoreCard";
import { PageFailure, StorePicture } from "./StorePicture";
import { describePermission, localized, toolsOf } from "./text";

const TABS = {
  about: IconInfoCircle,
  screenshots: IconPhoto,
  versions: IconHistory,
  permissions: IconShieldCheck,
  settings: IconSettings,
  draft: IconPencil,
  requests: IconMessageQuestion,
} as const;
type Tab = keyof typeof TABS;

/**
 * An app's page: its cover and icon, its README, its screenshots, its versions and what changed in
 * each, what it may do, and, once installed, its settings. Opened from a card or a notification.
 */
export function AppModal({
  appId,
  known,
  catalog,
  onAction,
  onClose,
}: {
  appId: string;
  /** What the list says of it, to name it before its page comes. */
  known?: AppStoreItem;
  /** A catalog is set up (a draft can be published). */
  catalog: boolean;
  onAction: (action: StoreAction, page: AppStorePage) => void;
  onClose: () => void;
}) {
  const t = useTranslations("apps");
  const tc = useTranslations("common");
  const locale = useLocale();
  const narrow = useMediaQuery("(max-width: 640px)") ?? false;
  const page = useAppStorePage(appId);
  const p = page.data;
  useHoldsEscape(true, onClose);
  const item = p?.item ?? known;
  const name = item ? localized(item.name, locale) : t("page.title");
  return (
    <Modal
      opened
      onClose={onClose}
      closeOnEscape={false}
      title={name}
      size={880}
      fullScreen={narrow}
      centered
      closeButtonProps={{ "aria-label": tc("close") }}
      classNames={{ title: "text-base font-semibold" }}
    >
      {page.isError ? (
        <PageFailure
          error={page.error}
          gone={t("page.gone")}
          retrying={page.isFetching}
          onRetry={() => void page.refetch()}
        />
      ) : !p ? (
        <div className="flex flex-col gap-3">
          <Skeleton h={140} radius="lg" />
          <Skeleton h={20} w="60%" />
          <Skeleton h={80} />
        </div>
      ) : (
        <Page page={p} catalog={catalog} onAction={(a) => onAction(a, p)} onClose={onClose} />
      )}
    </Modal>
  );
}

function Page({
  page,
  catalog,
  onAction,
  onClose,
}: {
  page: AppStorePage;
  catalog: boolean;
  onAction: (action: StoreAction) => void;
  onClose: () => void;
}) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const apps = useApps();
  const item = page.item;
  const local = apps.data?.apps.find((a) => a.app_id === item.app_id);
  const current = local?.installed
    ? local.versions.find((v) => v.checksum === local.installed?.checksum)
    : undefined;
  const on = !!(local?.installed?.enabled && !local.installed.blocked);
  const runnable = on && !!(current?.ui_entry || current?.has_page);
  const tabs: Tab[] = [
    "about",
    ...(page.screenshot_urls.length > 0 ? (["screenshots"] as const) : []),
    "versions",
    "permissions",
    ...(local?.installed ? (["settings"] as const) : []),
    ...(item.draft_id ? (["draft"] as const) : []),
    ...(page.requests.length > 0 ? (["requests"] as const) : []),
  ];
  const [tab, setTab] = useState<Tab | null>(null);
  const scroll = useScrollMemoryAround<HTMLDivElement>(`app/${item.app_id}/${tab ?? "about"}`);

  return (
    <div ref={scroll} className="flex flex-col gap-4">
      {page.catalog_error && (
        <Alert color="yellow" variant="light" title={t("catalogDown")}>
          {t("page.localOnly")}
        </Alert>
      )}
      {page.cover_url && (
        <StorePicture
          src={page.cover_url}
          alt=""
          className="aspect-[4/1] w-full rounded-2xl border border-line object-cover"
          standIn={null}
        />
      )}
      <header className="flex flex-wrap items-start gap-4">
        <StoreIcon url={item.icon_url} size={64} />
        <div className="min-w-0 flex-[1_1_240px]">
          <div className="text-sm text-muted">
            {page.author_url ? (
              <Anchor href={page.author_url} target="_blank" rel="noopener noreferrer" size="sm">
                {item.author}
              </Anchor>
            ) : (
              item.author
            )}
            {" · "}
            {t("versionLine", { version: item.installed ?? item.version })}
            {page.license && (
              <>
                {" · "}
                <LicenseBadge id={page.license} />
              </>
            )}
          </div>
          <p className="m-0 mt-1 text-sm">{localized(item.description, locale)}</p>
          <div className="mt-2 flex flex-wrap items-center gap-1">
            {item.categories.map((c) => (
              <WordBadge key={c} size="xs" variant="outline" color="gray">
                {t(`categories.${c}`)}
              </WordBadge>
            ))}
            <StoreBadges item={item} />
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {runnable && (
            <Button size="sm" onClick={() => onAction("open")}>
              {t("details.open")}
            </Button>
          )}
          {on && !!current?.apis.length && (
            <AppSetup appId={item.app_id} name={localized(item.name, locale)} />
          )}
          {on && current?.has_page && (
            <PublicAppButton appId={item.app_id} name={localized(item.name, locale)} />
          )}
          <StoreActions item={item} onAction={onAction} size="sm" limit={4} />
        </div>
      </header>
      {item.blocked && (
        <Alert color="red" variant="light" title={t("details.blockedTitle")}>
          {item.blocked}
        </Alert>
      )}

      <SideTabs
        label={localized(item.name, locale)}
        tabs={tabs.map((id) => ({
          id,
          icon: TABS[id],
          label:
            id === "screenshots"
              ? t("page.tabs.screenshotsCount", { count: page.screenshot_urls.length })
              : id === "requests"
                ? t("page.tabs.requestsCount", { count: page.requests.length })
                : t(`page.tabs.${id}`),
        }))}
        value={tab}
        onChange={setTab}
      >
        {(id) => (
          <>
            {id === "about" && (
              <>
                <About page={page} />
              </>
            )}
            {id === "screenshots" && (
              <>
                <Screenshots page={page} />
              </>
            )}
            {id === "versions" && (
              <>
                <Versions versions={page.versions} installed={page.item.installed} />
                {local && apps.data?.admin && (
                  <div className="mt-4">
                    <AppVersions app={local} />
                  </div>
                )}
              </>
            )}
            {id === "permissions" && (
              <>
                <Permissions page={page} />
                {current && (
                  <div className="mt-4">
                    <AppTools version={current} />
                  </div>
                )}
              </>
            )}
            {id === "settings" && (
              <>
                <div className="flex flex-col gap-4">{local && <AppSettings app={local} />}</div>
              </>
            )}
            {id === "draft" && (
              <>{item.draft_id && <DraftDetails id={item.draft_id} catalog={catalog} onGone={onClose} />}</>
            )}
            {id === "requests" && (
              <>
                <Requests page={page} />
              </>
            )}
          </>
        )}
      </SideTabs>
    </div>
  );
}

function About({ page }: { page: AppStorePage }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  return (
    <div className="flex flex-col gap-4">
      {page.readme ? (
        <Markdown wrapped source={page.readme} />
      ) : (
        <p className="m-0 text-sm">{localized(page.item.description, locale)}</p>
      )}
      {page.homepage && (
        <Anchor href={page.homepage} target="_blank" rel="noopener noreferrer" size="sm">
          {t("details.homepage")} · {hostOf(page.homepage)}
          <IconExternalLink size={12} className="ms-1 inline" aria-hidden="true" />
        </Anchor>
      )}
    </div>
  );
}

function hostOf(url: string) {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Up to ten pictures; one opens larger. */
function Screenshots({ page }: { page: AppStorePage }) {
  const t = useTranslations("apps");
  const tc = useTranslations("common");
  const locale = useLocale();
  const name = localized(page.item.name, locale);
  const [shown, setShown] = useState<string | null>(null);
  return (
    <>
      <ul className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2">
        {page.screenshot_urls.map((url, i) => (
          <li key={url}>
            <button
              type="button"
              onClick={() => setShown(url)}
              aria-label={t("page.screenshot", { name, n: i + 1 })}
              className="block w-full cursor-zoom-in overflow-hidden rounded-xl border border-line bg-surface p-0"
            >
              <StorePicture
                src={url}
                alt=""
                loading="lazy"
                className="block aspect-video w-full object-cover"
                standIn={<PictureMissing />}
              />
            </button>
          </li>
        ))}
      </ul>
      <Modal
        opened={shown !== null}
        onClose={() => setShown(null)}
        size="auto"
        centered
        withCloseButton
        title={name}
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        {shown && (
          <StorePicture
            src={shown}
            alt={t("page.screenshot", { name, n: page.screenshot_urls.indexOf(shown) + 1 })}
            className="block max-h-[80vh] max-w-full rounded-lg"
            standIn={<PictureMissing />}
          />
        )}
      </Modal>
    </>
  );
}

function PictureMissing() {
  const t = useTranslations("apps.page");
  return (
    <span className="grid aspect-video w-full place-items-center p-4 text-center text-xs text-muted">
      {t("pictureMissing")}
    </span>
  );
}

/** Each version in the catalog, newest first, with what changed. */
export function Versions({
  versions,
  installed,
}: {
  versions: {
    version: string;
    published_at?: string | null;
    compatible: boolean;
    bragnan?: string | null;
    changelog: string;
  }[];
  /** The one the person has. */
  installed?: string | null;
}) {
  const t = useTranslations("apps");
  const format = useFormatter();
  if (versions.length === 0) return <Empty>{t("page.noVersions")}</Empty>;
  return (
    <ol className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("page.tabs.versions")}>
      {versions.map((v) => (
        <li key={v.version} className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm font-semibold">{v.version}</span>
            {v.published_at && (
              <span className="text-xs text-muted">
                {format.dateTime(new Date(v.published_at), { dateStyle: "medium" })}
              </span>
            )}
            {installed === v.version && (
              <InfoBadge info={t("badgesInfo.yourVersion")} size="xs" variant="light" color="green">
                {t("badges.yourVersion")}
              </InfoBadge>
            )}
            {!v.compatible && (
              <InfoBadge
                info={t("badgesInfo.needsBragnan", { range: v.bragnan ?? "" })}
                size="xs"
                variant="light"
                color="yellow"
              >
                {t("badges.incompatible")}
              </InfoBadge>
            )}
          </div>
          {v.changelog ? (
            <Markdown wrapped source={v.changelog} className="text-sm" />
          ) : (
            <p className="m-0 text-xs text-muted">{t("page.noNotes")}</p>
          )}
        </li>
      ))}
    </ol>
  );
}

function Permissions({ page }: { page: AppStorePage }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const tools = toolsOf(page.tool_titles);
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-xs text-muted">{t("details.canIntro")}</p>
      {page.permissions.length === 0 ? (
        <p className="m-0 text-sm">{t("review.nothing")}</p>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("review.listLabel")}>
          {page.permissions.map((p) => (
            <li key={p} className="flex items-start gap-2 text-sm">
              <IconShieldCheck size={16} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
              <span>{describePermission(p, t, locale, tools)}</span>
            </li>
          ))}
        </ul>
      )}
      {page.new_permissions.length > 0 && (
        <Alert color="accent" variant="light" title={t("page.updateAsks")}>
          <ul className="m-0 flex list-none flex-col gap-1 p-0">
            {page.new_permissions.map((p) => (
              <li key={p} className="text-sm">
                {describePermission(p, t, locale, tools)}
              </li>
            ))}
          </ul>
        </Alert>
      )}
    </div>
  );
}

/** Administrators: the members who asked for this app. Installing it settles their requests. */
function Requests({ page }: { page: AppStorePage }) {
  const t = useTranslations("apps");
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const decline = useDeclineAppRequests();
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-xs text-muted">{t("page.requestsIntro")}</p>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("page.tabs.requests")}>
        {page.requests.map((r) => (
          <li key={r.id} className="rounded-xl border border-line bg-surface px-3 py-2">
            <span className="block text-sm font-medium">{r.user_name || t("page.someone")}</span>
            <span className="block text-xs text-muted">
              {format.dateTime(new Date(r.created_at), { dateStyle: "medium" })}
            </span>
            {r.note && <p className="m-0 mt-1 text-sm">{r.note}</p>}
          </li>
        ))}
      </ul>
      <div>
        <Button
          variant="default"
          size="compact-sm"
          loading={decline.isPending}
          onClick={() =>
            void sure("appRequests", {}, () =>
              decline.mutate(page.item.app_id, {
                onSuccess: () => notify.saved(t("page.declined")),
                onError: notify.error,
              }),
            )
          }
        >
          {t("page.decline")}
        </Button>
      </div>
    </div>
  );
}
