"use client";

import { Button } from "@mantine/core";
import { IconDownload, IconRefresh } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useAppRegistries, useAddFromRegistry, useRefreshAppRegistry, type RegistrySource } from "@/lib/api";
import { InfoBadge } from "../../Explain";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { describePermission, localized } from "./text";

/**
 * Administrators: the registries this instance reads (BRAGNAN_APP_REGISTRIES). Their signed index
 * is read on demand; a listed version is downloaded, checked against the index and added to the
 * catalogue, where people can install it as usual.
 */
export function RegistriesCard() {
  const t = useTranslations("registry.sources");
  const list = useAppRegistries(true);
  return (
    <Card id="apps-registries" title={t("title")} intro={t("intro")}>
      {!list.data ? (
        <ListSkeleton rows={1} />
      ) : list.data.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        list.data.map((s) => <Source key={s.url} source={s} />)
      )}
    </Card>
  );
}

function Source({ source }: { source: RegistrySource }) {
  const t = useTranslations("registry.sources");
  const ta = useTranslations("apps");
  const locale = useLocale();
  const format = useFormatter();
  const notify = useNotify();
  const refresh = useRefreshAppRegistry();
  const add = useAddFromRegistry();
  const title = source.name ?? source.url;
  return (
    <section className="flex flex-col gap-2 rounded-xl border border-line p-3" aria-label={title}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-medium">{title}</span>
          <span className="block truncate text-xs text-muted">
            {source.url}
            {source.fetched_at
              ? ` · ${t("readAt", { date: format.dateTime(new Date(source.fetched_at), { dateStyle: "medium", timeStyle: "short" }) })}`
              : ` · ${t("notRead")}`}
          </span>
        </span>
        <Button
          size="compact-sm"
          variant="default"
          loading={refresh.isPending}
          leftSection={<IconRefresh size={14} aria-hidden="true" />}
          onClick={() =>
            refresh.mutate(source.url, {
              onSuccess: (s) =>
                s.error ? notify.warn(t(`errors.${s.error}`)) : notify.saved(t("refreshed")),
              onError: notify.error,
            })
          }
        >
          {t("refresh")}
        </Button>
      </div>
      {source.error && (
        <p className="m-0 text-xs text-[--warn]" role="status">
          {t(`errors.${source.error}`)}
        </p>
      )}
      {source.fetched_at && source.apps.length === 0 && <Empty>{t("empty")}</Empty>}
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("appsOf", { name: title })}>
        {source.apps.map((a) => {
          const v = a.versions[0];
          if (!v) return null;
          const name = localized(a.name, locale);
          return (
            <li key={a.id} className="flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2">
              <div className="flex flex-wrap items-center gap-2">
                <span className="min-w-0 flex-1">
                  <span className="block text-sm">
                    {name} {v.version}
                  </span>
                  <span className="block truncate text-xs text-muted">
                    {localized(a.description, locale)} · {a.author} · {a.license}
                  </span>
                </span>
                {v.in_catalogue ? (
                  <InfoBadge info={t("inCatalogueInfo")} size="sm" variant="light" color="green">
                    {t("inCatalogue")}
                  </InfoBadge>
                ) : (
                  <Button
                    size="compact-sm"
                    loading={add.isPending && add.variables?.checksum === v.checksum}
                    leftSection={<IconDownload size={14} aria-hidden="true" />}
                    onClick={() =>
                      add.mutate(
                        { url: source.url, checksum: v.checksum },
                        { onSuccess: () => notify.saved(t("added", { name })), onError: notify.error },
                      )
                    }
                  >
                    {t("add")}
                  </Button>
                )}
              </div>
              <span className="text-xs text-muted">
                {v.permissions.length === 0
                  ? t("noPermissions")
                  : v.permissions.map((p) => describePermission(p, ta, locale)).join(" · ")}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
