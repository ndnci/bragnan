"use client";

import { Alert, Button, Loader } from "@mantine/core";
import { IconAlertTriangle, IconExternalLink, IconRefresh } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useCheckUpdates, useUpdates, type Release } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Card } from "./ui";

/** Administration → Updates (H-003): what is new, and how to update safely. Nothing installs from here. */
export function UpdatesSettings() {
  const t = useTranslations("updates");
  const tc = useTranslations();
  const format = useFormatter();
  const status = useUpdates();
  const checkNow = useCheckUpdates();

  if (status.isPending) return <Loader size="sm" aria-label={tc("common.loading")} />;
  if (status.isError) return <Alert color="red">{errorMessage(status.error, tc)}</Alert>;
  const s = status.data;
  const latest = s.releases[0];

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="updates-status"
        title={t("title")}
        intro={t("current", { version: s.current_version })}
        actions={
          s.enabled && (
            <Button
              size="xs"
              variant="default"
              leftSection={<IconRefresh size={14} />}
              loading={checkNow.isPending}
              onClick={() => checkNow.mutate()}
            >
              {t("checkNow")}
            </Button>
          )
        }
      >
        {!s.enabled ? (
          <div className="flex flex-col gap-2 text-sm">
            <p className="m-0">{t("off")}</p>
            <p className="m-0 text-muted">{t("offHow")}</p>
          </div>
        ) : (
          <div className="flex flex-col gap-2 text-sm" role="status">
            <p className="m-0">
              {latest
                ? t("available", { version: latest.version })
                : s.checked_at
                  ? t("upToDate")
                  : t("never")}
            </p>
            <p className="m-0 text-xs text-muted">
              {t("channel", { channel: s.channel ?? "stable" })}
              {s.checked_at &&
                ` · ${t("checkedAt", { time: format.dateTime(new Date(s.checked_at), { dateStyle: "medium", timeStyle: "short" }) })}`}
            </p>
            {s.error && (
              <p className="m-0 flex items-start gap-2 text-sm">
                <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
                {t(`errors.${s.error}`)}
              </p>
            )}
          </div>
        )}
      </Card>
      {s.releases.map((r) => (
        <ReleaseCard key={r.version} release={r} />
      ))}
      {latest && <HowTo release={latest} current={s.current_version} />}
    </div>
  );
}

function ReleaseCard({ release }: { release: Release }) {
  const t = useTranslations("updates");
  const locale = useLocale();
  const notes = release.notes[locale] ?? release.notes.en ?? Object.values(release.notes)[0];
  return (
    <Card
      id={`release-${release.version}`}
      title={t("whatsNew", { version: release.version })}
      intro={release.date}
      actions={
        release.url && (
          <Button
            component="a"
            href={release.url}
            target="_blank"
            rel="noopener noreferrer"
            size="compact-xs"
            variant="default"
            rightSection={<IconExternalLink size={12} />}
          >
            {t("fullNotes")}
          </Button>
        )
      }
    >
      {release.breaking && (
        <p className="m-0 flex items-start gap-2 rounded-xl border border-line bg-surface p-3 text-sm">
          <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
          {t("breaking")}
        </p>
      )}
      {notes ? (
        <p className="m-0 whitespace-pre-line text-sm">{notes}</p>
      ) : (
        <p className="m-0 text-sm text-muted">{t("noNotes")}</p>
      )}
      {Object.keys(release.images).length > 0 && (
        <dl className="m-0 flex flex-col gap-1 text-xs">
          {Object.entries(release.images).map(([name, digest]) => (
            <div key={name} className="flex min-w-0 gap-2">
              <dt className="shrink-0 text-muted">{name}</dt>
              <dd className="m-0 min-w-0 break-all font-mono">{digest}</dd>
            </div>
          ))}
        </dl>
      )}
    </Card>
  );
}

function HowTo({ release, current }: { release: Release; current: string }) {
  const t = useTranslations("updates");
  const code = "rounded-md bg-surface px-1.5 py-0.5 font-mono text-xs";
  return (
    <Card id="updates-how" title={t("howTitle")} intro={t("howIntro")}>
      <ol className="m-0 flex list-decimal flex-col gap-2 pl-5 text-sm">
        <li>
          {t("stepBackup")} <code className={code}>make backup</code>
        </li>
        <li>
          {t("stepVersion", { version: release.version })}{" "}
          <code className={code}>BRAGNAN_VERSION={release.version}</code>
        </li>
        <li>
          {t("stepPull")} <code className={code}>docker compose pull && docker compose up -d</code>
        </li>
        <li>{t("stepCheck")}</li>
      </ol>
      <p className="m-0 text-sm">
        {release.rollback === "safe"
          ? t("rollbackSafe", { version: current })
          : t("rollbackRestore", { version: current })}
      </p>
    </Card>
  );
}
