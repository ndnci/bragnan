"use client";

import { ActionIcon, Button, Modal, TextInput, Tooltip } from "@mantine/core";
import { IconBan, IconTrash, IconUpload } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAddAppPackage,
  useBlockApp,
  useRemoveAppPackage,
  useUnblockApp,
  type App,
  type AppsList,
} from "@/lib/api";
import { useSure } from "@/lib/useSure";
import { GiveFile } from "../../files/ChooseFile";
import { DisabledReason, InfoBadge, SubmitButton, Explained } from "../../Explain";
import { Card, Empty, useNotify } from "../ui";
import { appName } from "./text";

type BlockTarget = { app_id?: string; checksum?: string; signer?: string; label: string };

/** Administrators: add packages to the catalogue, and see or lift blocks. */
export function AppAdmin({ list }: { list: AppsList }) {
  const tips = useTranslations("tips");
  const t = useTranslations("apps.admin");
  const format = useFormatter();
  const locale = useLocale();
  const notify = useNotify();
  const add = useAddAppPackage();
  const unblock = useUnblockApp();
  const nameOf = (id?: string | null) => {
    const app = list.apps.find((a) => a.app_id === id);
    return app ? appName(app, locale) : (id ?? "");
  };
  const versionOf = (checksum: string) => {
    for (const a of list.apps) {
      const v = a.versions.find((x) => x.checksum === checksum);
      if (v) return `${appName(a, locale)} ${v.version}`;
    }
    return checksum.slice(0, 12);
  };
  return (
    <Card
      id="apps-admin"
      title={t("title")}
      intro={list.allow_unsigned ? t("introUnsigned") : t("intro")}
      actions={
        <GiveFile
          accept=".bragnan,application/zip,application/octet-stream"
          onChange={(file) =>
            file &&
            add.mutate(file, {
              onSuccess: () => notify.saved(t("added", { name: file.name })),
              onError: notify.error,
            })
          }
        >
          {(props) => (
            <Button
              {...props}
              size="compact-sm"
              loading={add.isPending}
              leftSection={<IconUpload size={14} aria-hidden="true" />}
            >
              {t("upload")}
            </Button>
          )}
        </GiveFile>
      }
    >
      <h4 className="m-0 text-xs font-semibold text-muted">{t("blocks")}</h4>
      {list.blocks.length === 0 ? (
        <Empty>{t("noBlocks")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("blocks")}>
          {list.blocks.map((b) => (
            <li
              key={b.id}
              className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <span className="words">
                <span className="block text-sm">
                  {b.app_id
                    ? t("blockedApp", { name: nameOf(b.app_id) })
                    : b.checksum
                      ? t("blockedVersion", { version: versionOf(b.checksum) })
                      : t("blockedPublisher", { key: (b.signer ?? "").slice(0, 16) })}
                </span>
                <span className="block text-xs text-muted">
                  {b.reason} · {format.dateTime(new Date(b.created_at), { dateStyle: "medium" })}
                </span>
              </span>
              <Explained info={tips("app.unblock")}>
                <Button
                  variant="default"
                  size="compact-sm"
                  loading={unblock.isPending}
                  onClick={() => unblock.mutate(b.id, { onError: notify.error })}
                >
                  {t("unblock")}
                </Button>
              </Explained>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

/** Administrators, on an app's page: its versions, who uses them, removal and blocks. */
export function AppVersions({ app }: { app: App }) {
  const tips = useTranslations("tips");
  const t = useTranslations("apps.admin");
  const tc = useTranslations("common");
  const format = useFormatter();
  const locale = useLocale();
  const notify = useNotify();
  const sure = useSure();
  const remove = useRemoveAppPackage();
  const block = useBlockApp();
  const [target, setTarget] = useState<BlockTarget | null>(null);
  const [reason, setReason] = useState("");
  const name = appName(app, locale);
  const signer = app.latest.signer;

  return (
    <Card
      id="app-versions"
      title={t("versions")}
      intro={t("versionsIntro")}
      actions={
        <Explained info={tips("app.block")}>
          <Button
            variant="light"
            color="red"
            size="compact-sm"
            leftSection={<IconBan size={14} aria-hidden="true" />}
            onClick={() => setTarget({ app_id: app.app_id, label: t("blockApp", { name }) })}
          >
            {t("blockAppShort")}
          </Button>
        </Explained>
      }
    >
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("versions")}>
        {app.versions.map((v) => (
          <li
            key={v.checksum}
            className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <span className="words">
              <span className="flex flex-wrap items-center gap-2 text-sm">
                {v.version}
                {v.blocked && (
                  <InfoBadge info={t("blockedInfo")} size="xs" variant="light" color="red">
                    {t("blockedBadge")}
                  </InfoBadge>
                )}
              </span>
              <span className="block text-xs text-muted">
                {t("versionLine", {
                  installs: v.installs ?? 0,
                  size: format.number(v.size / 1024, { maximumFractionDigits: 0 }),
                  date: format.dateTime(new Date(v.added_at), { dateStyle: "medium" }),
                })}
              </span>
            </span>
            <Tooltip label={t("blockVersion", { version: v.version })}>
              <ActionIcon
                variant="subtle"
                color="red"
                aria-label={t("blockVersion", { version: v.version })}
                onClick={() =>
                  setTarget({ checksum: v.checksum, label: t("blockVersion", { version: v.version }) })
                }
              >
                <IconBan size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
            <DisabledReason reason={(v.installs ?? 0) > 0 ? t("inUse") : null}>
              <Tooltip label={t("remove", { version: v.version })} disabled={(v.installs ?? 0) > 0}>
                <ActionIcon
                  variant="subtle"
                  color="red"
                  disabled={(v.installs ?? 0) > 0}
                  aria-label={t("remove", { version: v.version })}
                  onClick={() =>
                    void sure("appVersion", { version: v.version }, () =>
                      remove.mutate(v.checksum, { onError: notify.error }),
                    )
                  }
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </DisabledReason>
          </li>
        ))}
      </ul>
      {signer && (
        <div>
          <Explained info={tips("app.blockPublisher")}>
            <Button
              variant="subtle"
              color="red"
              size="compact-sm"
              onClick={() => setTarget({ signer, label: t("blockPublisher") })}
            >
              {t("blockPublisher")}
            </Button>
          </Explained>
        </div>
      )}
      <Modal
        opened={target !== null}
        onClose={() => setTarget(null)}
        title={target?.label}
        centered
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (!target || !reason.trim()) return;
            const { label: _label, ...body } = target;
            block.mutate(
              { ...body, reason: reason.trim() },
              {
                onSuccess: () => {
                  setTarget(null);
                  setReason("");
                },
                onError: notify.error,
              },
            );
          }}
        >
          <p className="m-0 text-sm">{t("blockBody")}</p>
          <TextInput
            label={t("reason")}
            description={t("reasonHint")}
            value={reason}
            maxLength={500}
            required
            onChange={(e) => setReason(e.currentTarget.value)}
          />
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => setTarget(null)}>
              {tc("cancel")}
            </Button>
            <SubmitButton color="red" loading={block.isPending} disabled={!reason.trim()}>
              {t("block")}
            </SubmitButton>
          </div>
        </form>
      </Modal>
    </Card>
  );
}
