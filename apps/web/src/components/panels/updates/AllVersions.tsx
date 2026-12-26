"use client";

import { Button, Pagination, Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronRight, IconHistory } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { InfoBadge } from "@/components/Explain";
import { FormModal } from "@/components/FormModal";
import { useVersions, type PublishedVersion } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { ReleaseReader } from "./ReleaseReader";

/** Every version of Bragnan, those before this one too, and what each changed (`/admin/updates/versions`). */
export function AllVersions() {
  const t = useTranslations("updates");
  const route = useUi((s) => s.route);
  const go = useUi((s) => s.go);
  const first = useVersions(1);
  const opened = route.panel === "admin" && route.section === "updates" && route.view === "versions";
  // The list comes with the first check that worked.
  const total = first.data?.total;
  return (
    <>
      {(total ?? 0) > 0 && (
        <Button
          size="xs"
          variant="default"
          className="self-start"
          leftSection={<IconHistory size={14} aria-hidden="true" />}
          onClick={() => go({ panel: "admin", section: "updates", view: "versions" })}
        >
          {t("versions.all", { count: total ?? 0 })}
        </Button>
      )}
      <FormModal
        opened={opened}
        onClose={() => go({ panel: "admin", section: "updates" }, { replace: true })}
        title={t("versions.title")}
        size="lg"
      >
        <List />
      </FormModal>
    </>
  );
}

function List() {
  const t = useTranslations("updates.versions");
  const tc = useTranslations();
  const [page, setPage] = useState(1);
  const [reading, setReading] = useState<PublishedVersion | null>(null);
  const list = useVersions(page);
  if (list.isError) return <Alert color="red">{errorMessage(list.error, tc)}</Alert>;
  if (!list.data) return <Skeleton height={320} radius="md" />;
  if (list.data.total === 0) return <p className="m-0 text-sm text-muted">{t("none")}</p>;
  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm text-muted">{t("intro")}</p>
      <ul
        className="m-0 flex list-none flex-col divide-y divide-line rounded-xl border border-line p-0"
        aria-busy={list.isPlaceholderData}
      >
        {list.data.versions.map((v) => (
          <li key={v.release.version}>
            <button
              type="button"
              className="flex w-full items-center gap-3 px-3.5 py-3 text-start hover:bg-surface"
              onClick={() => setReading(v)}
            >
              <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
                <span className="text-sm font-medium">Bragnan {v.release.version}</span>
                <About version={v} />
              </span>
              <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
            </button>
          </li>
        ))}
      </ul>
      {list.data.pages > 1 && (
        <Pagination
          size="sm"
          total={list.data.pages}
          value={page}
          onChange={setPage}
          getControlProps={(control) => ({ "aria-label": t(`pages.${control}`) })}
        />
      )}
      <ReleaseReader
        release={reading?.release ?? null}
        about={reading && <About version={reading} />}
        onClose={() => setReading(null)}
      />
    </div>
  );
}

/** Its day, and what it is on this server. */
function About({ version: v }: { version: PublishedVersion }) {
  const t = useTranslations("updates.versions");
  const format = useFormatter();
  const day = (at: string) => format.dateTime(new Date(at), { dateStyle: "medium" });
  return (
    <>
      <span className="text-xs text-muted">{day(`${v.release.date}T12:00:00Z`)}</span>
      {v.state === "current" && (
        <InfoBadge info={t("currentInfo")} size="sm" variant="light">
          {t("current")}
        </InfoBadge>
      )}
      {v.state === "newer" && (
        <InfoBadge info={t("newerInfo")} size="sm" variant="light" color="teal">
          {t("newer")}
        </InfoBadge>
      )}
      {v.release.channel === "beta" && (
        <InfoBadge info={t("betaInfo")} size="sm" variant="light" color="gray">
          {t("beta")}
        </InfoBadge>
      )}
      {v.first_ran_at && <span className="text-xs text-muted">{t("ran", { day: day(v.first_ran_at) })}</span>}
    </>
  );
}
