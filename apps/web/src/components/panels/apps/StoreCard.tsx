"use client";

import { Button } from "@mantine/core";
import { IconPuzzle, type Icon as TablerIcon } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import type { AppStoreItem } from "@/lib/api";
import type { ReactNode } from "react";
import { DisabledReason, InfoBadge, WordBadge } from "../../Explain";
import { StorePicture } from "./StorePicture";
import { localized } from "./text";

/** What a button of a card or of an app's page does; the panel runs it. */
export type StoreAction = "install" | "update" | "enable" | "disable" | "request" | "publish" | "open";

/** The actions the server listed that a person starts; `requested` and `in_review` only say where things stand. */
const STARTED = new Set<string>(["install", "update", "enable", "disable", "request", "publish"]);

export function StoreIcon({
  url,
  size = 48,
  icon: Icon = IconPuzzle,
}: {
  url?: string | null;
  size?: number;
  /** What stands in its place without a picture. */
  icon?: TablerIcon;
}) {
  const standIn = (
    <span
      className="grid shrink-0 place-items-center rounded-xl border border-line bg-surface text-accent"
      style={{ width: size, height: size }}
    >
      <Icon size={size * 0.5} stroke={1.5} aria-hidden="true" />
    </span>
  );
  if (!url) return standIn;
  return (
    <StorePicture
      src={url}
      alt=""
      width={size}
      height={size}
      loading="lazy"
      className="shrink-0 rounded-xl object-cover"
      standIn={standIn}
    />
  );
}

/** The state of an app in a few words: installed, turned off, an update, a draft, in review… */
export function StoreBadges({ item }: { item: AppStoreItem }) {
  const t = useTranslations("apps");
  return (
    <>
      {item.blocked && (
        <InfoBadge info={item.blocked} size="xs" variant="light" color="red">
          {t("badges.blocked")}
        </InfoBadge>
      )}
      {!item.compatible && !item.blocked && (
        <InfoBadge info={t("badgesInfo.incompatible")} size="xs" variant="light" color="yellow">
          {t("badges.incompatible")}
        </InfoBadge>
      )}
      {item.installed && item.enabled && (
        <InfoBadge info={t("badgesInfo.installed")} size="xs" variant="light" color="green">
          {t("badges.installed")}
        </InfoBadge>
      )}
      {item.installed && !item.enabled && (
        <InfoBadge info={t("badgesInfo.off")} size="xs" variant="light" color="gray">
          {t("badges.off")}
        </InfoBadge>
      )}
      {item.update && (
        <InfoBadge info={t("badgesInfo.update")} size="xs" variant="light" color="accent">
          {t("badges.updateTo", { version: item.update })}
        </InfoBadge>
      )}
      {item.draft_id && (
        <InfoBadge info={t("badgesInfo.draft")} size="xs" variant="light" color="grape">
          {t("badges.draft")}
        </InfoBadge>
      )}
      {item.publication === "accepted" && (
        <InfoBadge info={t("badgesInfo.published")} size="xs" variant="light" color="green">
          {t("badges.published")}
        </InfoBadge>
      )}
      {item.publication === "refused" && (
        <InfoBadge info={t("badgesInfo.refused")} size="xs" variant="light" color="red">
          {t("badges.refused")}
        </InfoBadge>
      )}
      {item.requests > 0 && (
        <InfoBadge info={t("badgesInfo.requests")} size="xs" variant="light" color="orange">
          {t("badges.requests", { count: item.requests })}
        </InfoBadge>
      )}
    </>
  );
}

/** The buttons the server decided for this app, the main one first and filled. */
export function StoreActions({
  item,
  onAction,
  size = "compact-sm",
  limit = 2,
}: {
  item: AppStoreItem;
  onAction: (action: StoreAction) => void;
  size?: string;
  /** How many buttons fit (a card shows two, the page all of them). */
  limit?: number;
}) {
  const t = useTranslations("apps.actions");
  const locale = useLocale();
  const name = localized(item.name, locale);
  const shown = item.actions.slice(0, limit);
  return (
    <>
      {shown.map((a, i) =>
        STARTED.has(a) ? (
          <Button
            key={a}
            size={size}
            variant={i === 0 && a !== "disable" && a !== "enable" ? "filled" : "default"}
            aria-label={`${t(a)} · ${name}`}
            onClick={() => onAction(a as StoreAction)}
          >
            {t(a)}
          </Button>
        ) : (
          <DisabledReason key={a} reason={t(`${a}Why`)}>
            <Button size={size} variant="default" disabled>
              {t(a)}
            </Button>
          </DisabledReason>
        ),
      )}
    </>
  );
}

/** One card of a catalog, of apps or of skills: what it is, its badges and what you can do. */
export function CatalogCard({
  name,
  line,
  icon,
  description,
  categories,
  badges,
  actions,
  onOpen,
}: {
  name: string;
  /** Who made it and its version. */
  line: string;
  icon: ReactNode;
  description: string;
  categories: string[];
  badges: ReactNode;
  actions: ReactNode;
  onOpen: () => void;
}) {
  const t = useTranslations("apps");
  return (
    <li className="flex min-w-0 flex-col gap-3 rounded-2xl border border-line bg-bg p-4 transition-colors hover:border-accent/50">
      <button
        type="button"
        onClick={onOpen}
        aria-label={t("openPage", { name })}
        className="flex min-w-0 cursor-pointer flex-col gap-3 border-0 bg-transparent p-0 text-start text-inherit"
      >
        <span className="flex min-w-0 items-center gap-3">
          {icon}
          <span className="min-w-0 flex-1">
            <span className="block truncate text-[15px] font-semibold">{name}</span>
            <span className="block truncate text-xs text-muted">{line}</span>
          </span>
        </span>
        <span className="line-clamp-2 min-h-[2.5em] text-sm text-muted">{description}</span>
      </button>
      {categories.length > 0 && (
        <ul className="m-0 flex list-none flex-wrap gap-1 p-0" aria-label={t("categoriesLabel")}>
          {categories.slice(0, 3).map((c) => (
            <li key={c}>
              <WordBadge size="xs" variant="outline" color="gray">
                {t(`categories.${c}`)}
              </WordBadge>
            </li>
          ))}
        </ul>
      )}
      <div className="mt-auto flex flex-wrap items-center justify-between gap-2">
        <span className="flex flex-wrap items-center gap-1">{badges}</span>
        <span className="flex flex-wrap items-center gap-2">{actions}</span>
      </div>
    </li>
  );
}

/** One app of the Apps screen: what it is, where it stands for you, and what you can do. */
export function StoreCard({
  item,
  onOpen,
  onAction,
}: {
  item: AppStoreItem;
  onOpen: () => void;
  onAction: (action: StoreAction) => void;
}) {
  const t = useTranslations("apps");
  const locale = useLocale();
  return (
    <CatalogCard
      name={localized(item.name, locale)}
      line={t("byLine", { author: item.author, version: item.installed ?? item.version })}
      icon={<StoreIcon url={item.icon_url} />}
      description={localized(item.description, locale)}
      categories={item.categories}
      badges={<StoreBadges item={item} />}
      actions={<StoreActions item={item} onAction={onAction} />}
      onOpen={onOpen}
    />
  );
}
