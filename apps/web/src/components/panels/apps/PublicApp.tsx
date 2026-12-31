"use client";

import { ActionIcon, Button, PasswordInput, Switch, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconExternalLink, IconWorld, IconWorldOff } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useCan, useOffered } from "@/lib/access";
import { useAppPage, usePublicApps, usePutPublicApp, useRemovePublicApp, type PublicApp } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { CopyLine } from "../../CopyLine";
import { DisabledReason } from "../../Explain";
import { FormModal } from "../../FormModal";
import { QrCode } from "../../QrCode";
import { Card, ListSkeleton, useNotify } from "../ui";

/** Puts the page of an app on the web, for people without an account (ADR-0202). Nothing where it is not offered. */
export function PublicAppButton({ appId, name }: { appId: string; name: string }) {
  const t = useTranslations("apps.public");
  const offered = useOffered("public_apps");
  const allowed = useCan("share_links");
  const [open, setOpen] = useState(false);
  const pages = usePublicApps(offered);
  const there = pages.data?.some((p) => p.app_id === appId);
  if (!offered || !(allowed || there)) return null;
  return (
    <>
      <Button
        size="sm"
        variant="default"
        leftSection={<IconWorld size={16} aria-hidden="true" />}
        onClick={() => setOpen(true)}
      >
        {there ? t("there") : t("put")}
      </Button>
      {open && <PublicAppWindow appId={appId} name={name} onClose={() => setOpen(false)} />}
    </>
  );
}

function PublicAppWindow({ appId, name, onClose }: { appId: string; name: string; onClose: () => void }) {
  const t = useTranslations("apps.public");
  const pages = usePublicApps(true);
  const page = useAppPage(appId);
  return (
    <FormModal opened onClose={onClose} title={t("title", { name })} size="lg">
      {pages.data && page.data ? (
        <Settings
          appId={appId}
          name={name}
          there={pages.data.find((p) => p.app_id === appId)}
          reads={page.data.connections.some((c) => c.reads.length > 0)}
          sends={page.data.connections.some((c) => c.sends.length > 0)}
        />
      ) : (
        <ListSkeleton />
      )}
    </FormModal>
  );
}

function Settings({
  appId,
  name,
  there,
  reads,
  sends,
}: {
  appId: string;
  name: string;
  there: PublicApp | undefined;
  reads: boolean;
  sends: boolean;
}) {
  const t = useTranslations("apps.public");
  const tc = useTranslations();
  const format = useFormatter();
  const notify = useNotify();
  const put = usePutPublicApp(appId);
  const remove = useRemovePublicApp();
  const sure = useSure();
  const [live, setLive] = useState(there?.live ?? false);
  const [locked, setLocked] = useState(there?.locked ?? false);
  const [password, setPassword] = useState("");
  const wrong = put.error ? fieldErrors(put.error, tc) : {};
  const same = !!there && !there.outdated && live === there.live && locked === there.locked && !password;
  const needs = locked && !there?.locked && !password;
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        put.mutate(
          { live, locked, password: locked && password ? password : null },
          {
            onSuccess: () => {
              setPassword("");
              notify.saved();
            },
          },
        );
      }}
    >
      {there ? (
        <section className="flex flex-wrap items-start gap-4" aria-label={t("address")}>
          <QrCode value={there.url} alt={t("qr")} size={128} />
          <div className="flex min-w-0 flex-[1_1_260px] flex-col gap-2">
            <CopyLine text={there.url} label={t("address")} />
            <span className="text-xs text-muted">
              {t("facts", {
                since: format.dateTime(new Date(there.created_at), { dateStyle: "medium" }),
                opened: there.opened,
              })}
            </span>
            <Button
              component="a"
              href={there.url}
              target="_blank"
              rel="noopener noreferrer"
              size="compact-sm"
              variant="default"
              className="self-start"
              leftSection={<IconExternalLink size={14} aria-hidden="true" />}
            >
              {t("see")}
            </Button>
          </div>
        </section>
      ) : (
        <>
          <p className="m-0 text-sm">{t("intro")}</p>
          <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-sm text-muted">
            <li>{t("copy")}</li>
            {sends && <li>{t("sends")}</li>}
            <li>{t("stop")}</li>
          </ul>
        </>
      )}
      {there?.outdated && (
        <Alert color="yellow" variant="light" title={t("outdated")}>
          {t("outdatedBody", {
            day: format.dateTime(new Date(there.updated_at), { dateStyle: "medium" }),
          })}
        </Alert>
      )}
      {reads && (
        <Switch
          color="accent"
          checked={live}
          onChange={(e) => setLive(e.currentTarget.checked)}
          label={t("live")}
          description={t("liveHint")}
        />
      )}
      <Switch
        color="accent"
        checked={locked}
        onChange={(e) => setLocked(e.currentTarget.checked)}
        label={t("locked")}
        description={t("lockedHint")}
      />
      {locked && (
        <PasswordInput
          label={there?.locked ? t("newPassword") : t("password")}
          description={there?.locked ? t("newPasswordHint") : t("passwordHint")}
          value={password}
          minLength={6}
          maxLength={128}
          autoComplete="new-password"
          error={wrong.password}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
      )}
      {put.error && !wrong.password && (
        <Alert color="red" variant="light">
          {wrong.app ?? errorMessage(put.error, tc)}
        </Alert>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {there && (
          <Button
            variant="light"
            color="red"
            className="me-auto"
            leftSection={<IconWorldOff size={16} aria-hidden="true" />}
            loading={remove.isPending}
            onClick={() =>
              sure("publicApp", { name }, () =>
                remove.mutate(appId, { onSuccess: () => notify.saved(), onError: notify.error }),
              )
            }
          >
            {t("remove")}
          </Button>
        )}
        <DisabledReason reason={same ? t("same") : needs ? t("needsPassword") : null}>
          <Button type="submit" disabled={same || needs} loading={put.isPending}>
            {there ? (there.outdated ? t("update") : tc("common.save")) : t("put")}
          </Button>
        </DisabledReason>
      </div>
    </form>
  );
}

/** The person's pages on the web, to take them off. Nothing without one. */
export function PublicApps() {
  const t = useTranslations("apps.public");
  const format = useFormatter();
  const notify = useNotify();
  const pages = usePublicApps(true);
  const remove = useRemovePublicApp();
  const sure = useSure();
  if (!pages.data?.length) return null;
  return (
    <Card id="public-apps" title={t("mine")} intro={t("mineIntro")}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("mine")}>
        {pages.data.map((p) => (
          <li
            key={p.app_id}
            className="flex items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <span className="words min-w-0 text-xs text-muted">
              <a
                href={p.url}
                target="_blank"
                rel="noopener noreferrer"
                className="block text-[13px] font-medium text-ink"
                dir="auto"
              >
                {p.title}
              </a>
              {t("facts", {
                since: format.dateTime(new Date(p.created_at), { dateStyle: "medium" }),
                opened: p.opened,
              })}
              {p.locked && ` · ${t("withPassword")}`}
            </span>
            <Tooltip label={t("remove")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={`${t("remove")}: ${p.title}`}
                data-does={t("remove")}
                loading={remove.isPending && remove.variables === p.app_id}
                onClick={() =>
                  sure("publicApp", { name: p.title }, () =>
                    remove.mutate(p.app_id, { onSuccess: () => notify.saved(), onError: notify.error }),
                  )
                }
              >
                <IconWorldOff size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </li>
        ))}
      </ul>
    </Card>
  );
}
