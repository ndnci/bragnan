"use client";

import { Button, PasswordInput, Progress, Switch, TextInput } from "@mantine/core";
import { IconCheck, IconPlugConnected, IconPlus, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  useActivateStorageBackend,
  useCreateStorageBackend,
  useDeleteStorageBackend,
  useStorageBackends,
  useStorageUsage,
  useTestStorageBackend,
  type NewS3Backend,
  type StorageBackend,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { regionOptions } from "@/lib/reference";
import { DisabledReason, InfoBadge, Explained } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { formatBytes } from "./files/format";
import { StorageMigration } from "./StorageMigration";
import { Card, PanelSkeleton, useNotify, ListSkeleton } from "./ui";
import { Select } from "../Select";

/** My Bragnan → Storage: how much of your space you use (S-001). */
export function StorageSettings() {
  return <UsageCard />;
}

/** Administration → File storage: where everyone's files are kept, and moving them (S-001). */
export function StorageLocations() {
  return (
    <div className="flex flex-col gap-4">
      <Backends />
      <Migration />
    </div>
  );
}

function UsageCard() {
  const t = useTranslations("files");
  const usage = useStorageUsage();
  if (!usage.data) return <PanelSkeleton />;
  const { used, quota, in_trash } = usage.data;
  return (
    <Card id="storage-usage" title={t("usage.title")} intro={t("usage.intro")}>
      <div className="flex flex-col gap-2">
        <span className="text-sm">
          {quota
            ? t("usage.ofQuota", { used: formatBytes(used), quota: formatBytes(quota) })
            : t("usage.unlimited", { used: formatBytes(used) })}
        </span>
        {quota ? (
          <Progress
            value={Math.min(100, (used / quota) * 100)}
            color="accent"
            size="sm"
            aria-label={t("usage.label")}
          />
        ) : null}
        {in_trash > 0 && (
          <span className="text-xs text-muted">{t("usage.inTrash", { size: formatBytes(in_trash) })}</span>
        )}
      </div>
    </Card>
  );
}

function Migration() {
  const list = useStorageBackends(true);
  return list.data ? <StorageMigration backends={list.data} /> : null;
}

function Backends() {
  const t = useTranslations("storage");
  const list = useStorageBackends(true);
  const notify = useNotify();
  const test = useTestStorageBackend();
  const [adding, setAdding] = useState(false);
  // Test right away: activation needs a successful test.
  const added = (b: StorageBackend) => {
    setAdding(false);
    notify.saved();
    test.mutate(b.id, { onError: notify.error });
  };
  return (
    <Card
      id="storage-backends"
      title={t("title")}
      intro={t("intro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("add")}
        </Button>
      }
    >
      {!list.data ? (
        <ListSkeleton />
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {list.data.map((b) => (
            <BackendRow key={b.id} backend={b} />
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")}>
        <NewBackend onAdded={added} onCancel={() => setAdding(false)} />
      </FormModal>
    </Card>
  );
}

function BackendRow({ backend: b }: { backend: StorageBackend }) {
  const tips = useTranslations("tips");
  const t = useTranslations("storage");
  const format = useFormatter();
  const notify = useNotify();
  const test = useTestStorageBackend();
  const activate = useActivateStorageBackend();
  const remove = useDeleteStorageBackend();
  const cfg = b.config as { endpoint?: string; bucket?: string; prefix?: string };
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex flex-wrap items-center gap-3">
        <span className="words">
          <span className="block text-sm">{b.kind === "local" ? t("local") : b.label}</span>
          <span className="flex flex-wrap items-center gap-x-2 text-xs text-muted">
            {b.kind === "s3" ? (
              <span className="truncate">
                {cfg.endpoint} · {cfg.bucket}
                {cfg.prefix ? `/${cfg.prefix}` : ""}
              </span>
            ) : (
              <span>{t("localHelp")}</span>
            )}
            <span aria-hidden="true">·</span>
            <span>{t("holds", { count: b.objects, size: formatBytes(b.bytes) })}</span>
            {b.key_hint && (
              <>
                <span aria-hidden="true">·</span>
                <span>{t("keyHint", { hint: b.key_hint })}</span>
              </>
            )}
          </span>
        </span>
        {b.is_active && (
          <InfoBadge info={t("activeInfo")} size="sm" variant="light" color="accent">
            {t("active")}
          </InfoBadge>
        )}
        {b.last_test_ok != null && (
          <InfoBadge
            info={b.last_test_ok ? t("testOkInfo") : t("testFailedInfo")}
            size="sm"
            variant="light"
            color={b.last_test_ok ? "accent" : "red"}
          >
            {b.last_test_ok ? t("testOk") : t("testFailed")}
          </InfoBadge>
        )}
      </div>
      {b.last_test_ok === false && b.last_test_error && <Notice>{b.last_test_error}</Notice>}
      {b.last_test_at && (
        <p className="m-0 text-xs text-muted">
          {t("lastTest", {
            date: format.dateTime(new Date(b.last_test_at), { dateStyle: "medium", timeStyle: "short" }),
          })}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Explained info={tips("storage.test")}>
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
            loading={test.isPending}
            onClick={() => test.mutate(b.id, { onError: notify.error })}
          >
            {t("test")}
          </Button>
        </Explained>
        {!b.is_active && (
          <DisabledReason
            info={tips("storage.activate")}
            reason={b.kind === "s3" && b.last_test_ok !== true ? t("activateNeeds") : null}
          >
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconCheck size={14} aria-hidden="true" />}
              loading={activate.isPending}
              disabled={b.kind === "s3" && b.last_test_ok !== true}
              onClick={async () => {
                const name = b.kind === "local" ? t("local") : b.label;
                const asked = {
                  message: t("activateConfirm", { name }),
                  confirmLabel: t("activate"),
                  danger: false,
                };
                if (await confirmAction(asked)) {
                  activate.mutate(b.id, {
                    onError: notify.error,
                    onSuccess: () => notify.saved(t("activated")),
                  });
                }
              }}
            >
              {t("activate")}
            </Button>
          </DisabledReason>
        )}
        {b.kind === "s3" && !b.is_active && b.objects === 0 && (
          <Button
            size="compact-sm"
            variant="subtle"
            color="red"
            leftSection={<IconTrash size={14} aria-hidden="true" />}
            loading={remove.isPending}
            onClick={async () => {
              if (
                await confirmAction({
                  message: t("deleteConfirm", { name: b.label }),
                  confirmLabel: t("delete"),
                })
              )
                remove.mutate(b.id, { onError: notify.error });
            }}
          >
            {t("delete")}
          </Button>
        )}
      </div>
    </li>
  );
}

const EMPTY: NewS3Backend = {
  label: "",
  endpoint: "",
  region: "",
  bucket: "",
  prefix: "",
  path_style: false,
  access_key: "",
  secret_key: "",
  allow_private: false,
};

function NewBackend({ onAdded, onCancel }: { onAdded: (b: StorageBackend) => void; onCancel: () => void }) {
  const t = useTranslations("storage");
  const tc = useTranslations();
  const notify = useNotify();
  const create = useCreateStorageBackend();
  const [form, setForm] = useState<NewS3Backend>(EMPTY);
  const errors = fieldErrors(create.error, tc);
  const set = (k: keyof NewS3Backend) => (e: React.ChangeEvent<HTMLInputElement>) =>
    setForm({ ...form, [k]: e.currentTarget.value });

  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("add")}
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(form, { onSuccess: onAdded, onError: notify.error });
      }}
    >
      <p className="m-0 text-xs text-muted">{t("s3Help")}</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          label={t("fields.label")}
          value={form.label}
          onChange={set("label")}
          required
          error={errors.label}
        />
        <TextInput
          label={t("fields.endpoint")}
          placeholder="https://s3.eu-west-3.amazonaws.com"
          value={form.endpoint}
          onChange={set("endpoint")}
          required
          error={errors.endpoint}
        />
        <Select
          label={t("fields.region")}
          description={tc("common.regionHelp")}
          placeholder="eu-west-3"
          data={regionOptions}
          creatable
          allowDeselect={false}
          value={form.region || null}
          onChange={(region) => setForm({ ...form, region: region ?? "" })}
          required
          error={errors.region}
        />
        <TextInput
          label={t("fields.bucket")}
          value={form.bucket}
          onChange={set("bucket")}
          required
          error={errors.bucket}
        />
        <TextInput
          label={t("fields.accessKey")}
          value={form.access_key}
          onChange={set("access_key")}
          required
          autoComplete="off"
          error={errors.access_key}
        />
        <PasswordInput
          label={t("fields.secretKey")}
          value={form.secret_key}
          onChange={set("secret_key")}
          required
          autoComplete="new-password"
          error={errors.secret_key}
        />
        <TextInput
          className="sm:col-span-2"
          label={t("fields.prefix")}
          description={t("fields.prefixHelp")}
          value={form.prefix}
          onChange={set("prefix")}
          error={errors.prefix}
        />
      </div>
      <Switch
        label={t("fields.pathStyle")}
        description={t("fields.pathStyleHelp")}
        checked={form.path_style}
        onChange={(e) => setForm({ ...form, path_style: e.currentTarget.checked })}
      />
      <Switch
        label={t("fields.allowPrivate")}
        description={t("fields.allowPrivateHelp")}
        checked={form.allow_private}
        onChange={(e) => setForm({ ...form, allow_private: e.currentTarget.checked })}
      />
      <FormActions onCancel={onCancel}>
        <Button type="submit" loading={create.isPending}>
          {t("save")}
        </Button>
      </FormActions>
    </form>
  );
}
