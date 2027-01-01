"use client";

import { Anchor, Button, Modal, Skeleton, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import { IconExternalLink, IconBulb, IconHistory, IconListCheck, IconSearch } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useCatalogSkill,
  useInstallCatalogSkill,
  useSkillCatalog,
  type CatalogSkill,
  type CatalogSkillPage,
} from "@/lib/api";
import { Markdown } from "@/components/Markdown";
import { useScrollMemoryAround } from "@/lib/scrollMemory";
import { usePanelRoute, useUi } from "@/lib/store";
import { DisabledReason, InfoBadge, WordBadge } from "../../Explain";
import { useHoldsEscape } from "../../FormModal";
import { Select } from "../../Select";
import { LicenseBadge } from "../../LicenseSelect";
import { SideTabs } from "../../SideTabs";
import { Empty, PanelSkeleton, useNotify } from "../ui";
import { Versions } from "./AppModal";
import { CatalogCard, StoreIcon } from "./StoreCard";
import { PageFailure } from "./StorePicture";
import { localized } from "./text";

/**
 * The skills other people published (ADR-0088). Installing one brings it here waiting for review:
 * the assistant uses it only once the person has read and approved it.
 */
export function SkillCatalog() {
  const t = useTranslations("skills.catalog");
  const ta = useTranslations("apps");
  const tc = useTranslations("common");
  const locale = useLocale();
  const { entry } = usePanelRoute("skills");
  const go = useUi((s) => s.go);
  const [query, setQuery] = useState("");
  const [q] = useDebouncedValue(query.trim(), 300);
  const [category, setCategory] = useState<string | null>(null);
  const list = useSkillCatalog({ q, category });
  const open = (id?: string) => go({ panel: "skills", view: "catalog", entry: id });

  const first = list.data?.pages[0];
  const seen = new Set<string>();
  const items = (list.data?.pages ?? [])
    .flatMap((p) => p.items)
    .filter((i) => !seen.has(i.id) && seen.add(i.id));

  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm text-muted">{t("intro")}</p>
      {first && !first.catalog.configured ? (
        <Empty>{t("notConfigured")}</Empty>
      ) : (
        <>
          <div className="flex flex-wrap items-end gap-2">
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
              aria-label={ta("category")}
              placeholder={ta("allCategories")}
              clearable
              value={category}
              onChange={setCategory}
              data={(first?.categories ?? []).map((c) => ({ value: c, label: ta(`categories.${c}`) }))}
              comboboxProps={{ withinPortal: true }}
            />
          </div>
          {first?.catalog.error && (
            <Alert color="yellow" variant="light" title={t("down")}>
              <div className="flex flex-col items-start gap-3">
                {t("downBody")}
                <Button
                  size="compact-sm"
                  variant="default"
                  loading={list.isRefetching}
                  onClick={() => void list.refetch()}
                >
                  {tc("retry")}
                </Button>
              </div>
            </Alert>
          )}
          {!list.data ? (
            <PanelSkeleton rows={3} />
          ) : items.length === 0 ? (
            !first?.catalog.error && <Empty>{q || category ? t("emptySearch") : t("empty")}</Empty>
          ) : (
            <ul
              className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2 lg:grid-cols-3"
              aria-label={t("listLabel")}
            >
              {items.map((item) => (
                <CatalogCard
                  key={item.id}
                  name={localized(item.name, locale)}
                  line={ta("byLine", { author: item.author, version: item.installed ?? item.version })}
                  icon={<SkillIcon url={item.icon_url} />}
                  description={localized(item.description, locale)}
                  categories={item.categories}
                  badges={<Badges item={item} />}
                  actions={<Actions item={item} />}
                  onOpen={() => open(item.id)}
                />
              ))}
            </ul>
          )}
          {list.hasNextPage && (
            <Button
              variant="default"
              className="self-center"
              loading={list.isFetchingNextPage}
              onClick={() => void list.fetchNextPage()}
            >
              {ta("more")}
            </Button>
          )}
        </>
      )}
      {entry && <SkillPage id={entry} onClose={() => open()} />}
    </div>
  );
}

function SkillIcon({ url, size = 48 }: { url?: string | null; size?: number }) {
  return <StoreIcon url={url} size={size} icon={IconBulb} />;
}

function Badges({ item }: { item: CatalogSkill }) {
  const t = useTranslations("skills.catalog");
  const ta = useTranslations("apps");
  return (
    <>
      {!item.compatible && (
        <InfoBadge info={t("incompatibleInfo")} size="xs" variant="light" color="yellow">
          {ta("badges.incompatible")}
        </InfoBadge>
      )}
      {item.installed && (
        <InfoBadge info={t("installedInfo")} size="xs" variant="light" color="green">
          {ta("badges.installed")}
        </InfoBadge>
      )}
      {item.update && (
        <InfoBadge info={t("updateInfo")} size="xs" variant="light" color="accent">
          {ta("badges.updateTo", { version: item.version })}
        </InfoBadge>
      )}
    </>
  );
}

/** Install or update, then read it: both end on the skill, waiting for the person's approval. */
function Actions({ item, size = "compact-sm" }: { item: CatalogSkill; size?: string }) {
  const t = useTranslations("skills.catalog");
  const locale = useLocale();
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const install = useInstallCatalogSkill();
  const name = localized(item.name, locale);
  const start = () =>
    install.mutate(item.id, {
      onSuccess: (s) => {
        notify.saved(t("toReview", { name }));
        go({ panel: "skills", skill: s.id });
      },
      onError: notify.error,
    });
  return (
    <>
      {(!item.installed || item.update) && (
        <DisabledReason reason={item.compatible ? null : t("incompatibleInfo")}>
          <Button
            size={size}
            aria-label={`${t(item.update ? "update" : "install")} · ${name}`}
            disabled={!item.compatible}
            loading={install.isPending}
            onClick={start}
          >
            {t(item.update ? "update" : "install")}
          </Button>
        </DisabledReason>
      )}
      {item.skill_id && (
        <Button
          size={size}
          variant="default"
          aria-label={`${t("open")} · ${name}`}
          onClick={() => go({ panel: "skills", skill: item.skill_id! })}
        >
          {t("open")}
        </Button>
      )}
    </>
  );
}

/** A skill's page: its whole procedure, read before installing, and its versions. */
function SkillPage({ id, onClose }: { id: string; onClose: () => void }) {
  const t = useTranslations("skills.catalog");
  const tc = useTranslations("common");
  const locale = useLocale();
  const narrow = useMediaQuery("(max-width: 640px)") ?? false;
  const page = useCatalogSkill(id);
  const p = page.data;
  useHoldsEscape(true, onClose);
  return (
    <Modal
      opened
      onClose={onClose}
      closeOnEscape={false}
      title={p ? localized(p.item.name, locale) : t("pageTitle")}
      size={880}
      fullScreen={narrow}
      centered
      closeButtonProps={{ "aria-label": tc("close") }}
      classNames={{ title: "text-base font-semibold" }}
    >
      {page.isError ? (
        <PageFailure
          error={page.error}
          gone={t("gone")}
          retrying={page.isFetching}
          onRetry={() => void page.refetch()}
        />
      ) : !p ? (
        <div className="flex flex-col gap-3">
          <Skeleton h={64} radius="lg" />
          <Skeleton h={20} w="60%" />
          <Skeleton h={80} />
        </div>
      ) : (
        <Page page={p} />
      )}
    </Modal>
  );
}

function Page({ page }: { page: CatalogSkillPage }) {
  const t = useTranslations("skills.catalog");
  const ta = useTranslations("apps");
  const locale = useLocale();
  const item = page.item;
  const [tab, setTab] = useState<"about" | "versions" | null>(null);
  const scroll = useScrollMemoryAround<HTMLDivElement>(`skill/${item.id}/${tab ?? "about"}`);
  return (
    <div ref={scroll} className="flex flex-col gap-4">
      <header className="flex flex-wrap items-start gap-4">
        <SkillIcon url={item.icon_url} size={64} />
        <div className="min-w-0 flex-[1_1_240px]">
          <div className="text-sm text-muted">
            {item.author}
            {" · "}
            {ta("versionLine", { version: item.installed ?? item.version })}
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
                {ta(`categories.${c}`)}
              </WordBadge>
            ))}
            <Badges item={item} />
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Actions item={item} size="sm" />
        </div>
      </header>
      <p className="m-0 text-xs text-muted">{t("reviewNote")}</p>
      <SideTabs
        label={localized(item.name, locale)}
        tabs={[
          { id: "about", label: t("steps"), icon: IconListCheck },
          { id: "versions", label: ta("page.tabs.versions"), icon: IconHistory },
        ]}
        value={tab}
        onChange={setTab}
      >
        {(id) =>
          id === "about" ? (
            <div className="flex flex-col gap-4">
              <Markdown wrapped source={page.readme} />
              {page.homepage && (
                <Anchor href={page.homepage} target="_blank" rel="noopener noreferrer" size="sm">
                  {ta("details.homepage")}
                  <IconExternalLink size={12} className="ms-1 inline" aria-hidden="true" />
                </Anchor>
              )}
            </div>
          ) : (
            <Versions versions={page.versions} installed={item.installed} />
          )
        }
      </SideTabs>
    </div>
  );
}
