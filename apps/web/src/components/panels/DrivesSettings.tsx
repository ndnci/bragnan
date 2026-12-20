"use client";

import { ActionIcon, Button, Checkbox, Menu, PasswordInput, Switch, TextInput, Tooltip } from "@mantine/core";
import {
  IconBrandDropbox,
  IconBrandGoogleDrive,
  IconBrandOnedrive,
  IconBucket,
  IconCloud,
  IconDots,
  IconFolderOpen,
  IconLogin2,
  IconPencil,
  IconRefresh,
  IconShare,
  IconTrash,
} from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { useCan } from "@/lib/access";
import {
  goToSignIn,
  useAddS3Drive,
  useAddWebDavDrive,
  useDrives,
  useDriveShares,
  useMe,
  useRemoveDrive,
  useRenameDrive,
  useSetDriveShares,
  useStartDriveSignIn,
  useTestDrive,
  type Drive,
  type DriveKind,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { regionOptions } from "@/lib/reference";
import { useUi } from "@/lib/store";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

const KINDS: DriveKind[] = ["google_drive", "onedrive", "dropbox", "webdav", "s3"];
const SIGNED_IN: DriveKind[] = ["google_drive", "onedrive", "dropbox"];

export function DriveIcon({ kind, size = 18 }: { kind: DriveKind; size?: number }) {
  const props = { size, stroke: 1.6, "aria-hidden": true } as const;
  if (kind === "google_drive") return <IconBrandGoogleDrive {...props} />;
  if (kind === "onedrive") return <IconBrandOnedrive {...props} />;
  if (kind === "dropbox") return <IconBrandDropbox {...props} />;
  if (kind === "s3") return <IconBucket {...props} />;
  return <IconCloud {...props} />;
}

/** Where the drive lives, for its owner: the account, the address or the bucket. */
function whereabouts(d: Drive): string {
  const c = (d.config ?? {}) as { account?: string; url?: string; bucket?: string; endpoint?: string };
  if (c.account) return c.account;
  if (c.url) return c.url.replace(/^https?:\/\//, "");
  if (c.bucket) return c.endpoint ? `${c.bucket} · ${c.endpoint.replace(/^https?:\/\//, "")}` : c.bucket;
  return "";
}

/** My Bragnan → Drives (ADR-0072): the person's own drives, those shared with them, and adding one. */
export function DrivesSettings() {
  const t = useTranslations("drives");
  const tc = useTranslations();
  const me = useMe();
  const admin = useCan("connections");
  const { data, isLoading, error, refetch } = useDrives();
  const start = useStartDriveSignIn();
  const notify = useNotify();
  const [adding, setAdding] = useState<"webdav" | "s3" | null>(null);
  const kinds = data?.kinds ?? [];

  return (
    <div className="flex flex-col gap-4">
      <Card id="drives-title" title={t("title")} intro={t("intro")}>
        {isLoading ? (
          <ListSkeleton rows={2} />
        ) : error ? (
          <div className="flex items-center gap-3 text-sm">
            {errorMessage(error, tc)}
            <Button size="xs" variant="default" onClick={() => refetch()}>
              {tc("common.retry")}
            </Button>
          </div>
        ) : !data?.drives.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
            {data.drives.map((d) => (
              <DriveRow key={d.id} drive={d} admin={admin} googleFull={data.google_full_access} />
            ))}
          </ul>
        )}
      </Card>

      <Card id="drives-add" title={t("add.title")} intro={t("add.intro")}>
        <div className="flex flex-wrap gap-2">
          {KINDS.map((kind) => {
            const info = kinds.find((k) => k.kind === kind);
            const off = info && !info.available;
            const reason = off ? t(info.setting ? "add.notConfiguredAdmin" : "add.notConfigured") : null;
            return (
              <DisabledReason key={kind} reason={reason}>
                <Button
                  variant="default"
                  leftSection={<DriveIcon kind={kind} size={16} />}
                  disabled={!!off}
                  loading={start.isPending && start.variables?.kind === kind}
                  onClick={() => {
                    if (kind === "webdav" || kind === "s3") {
                      setAdding(kind);
                      return;
                    }
                    start.mutate({ kind }, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error });
                  }}
                >
                  {t(`kinds.${kind}`)}
                </Button>
              </DisabledReason>
            );
          })}
        </div>
        {kinds.some((k) => !k.available && k.setting) && <OpenOption section="services" />}
        <p className="m-0 text-xs text-muted">
          {data?.google_full_access ? t("add.googleFull") : t("add.googleFileOnly")}
        </p>
      </Card>

      <FormModal opened={adding === "webdav"} onClose={() => setAdding(null)} title={t("kinds.webdav")}>
        <WebDavForm admin={admin} onDone={() => setAdding(null)} />
      </FormModal>
      <FormModal opened={adding === "s3"} onClose={() => setAdding(null)} title={t("kinds.s3")}>
        <S3Form admin={admin} onDone={() => setAdding(null)} />
      </FormModal>
    </div>
  );
}

const STATUSES = ["active", "needs_sign_in", "unreachable", "refused"] as const;

function DriveRow({ drive: d, admin, googleFull }: { drive: Drive; admin: boolean; googleFull: boolean }) {
  const t = useTranslations("drives");
  const notify = useNotify();
  const openDrive = useUi((s) => s.openDrive);
  const check = useTestDrive();
  const remove = useRemoveDrive();
  const start = useStartDriveSignIn();
  const [renaming, setRenaming] = useState(false);
  const [sharing, setSharing] = useState(false);
  const own = d.access === "owner";
  const status = (STATUSES as readonly string[]).includes(d.status) ? d.status : "unreachable";
  const signedIn = SIGNED_IN.includes(d.kind);
  const where = own ? whereabouts(d) : "";
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex min-w-0 flex-1 basis-[240px] items-center gap-3">
        <span className="text-accent">
          <DriveIcon kind={d.kind} size={20} />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <b className="truncate text-[13px] font-medium">{d.label}</b>
            <InfoBadge
              info={t(`statusInfo.${status}`)}
              size="sm"
              variant="dot"
              color={status === "active" ? "teal" : status === "unreachable" ? "yellow" : "red"}
            >
              {t(`status.${status}`)}
            </InfoBadge>
            {!own && (
              <InfoBadge
                info={t(d.access === "write" ? "sharedWriteInfo" : "sharedReadInfo", {
                  name: d.owner_name ?? "",
                })}
                size="sm"
                variant="light"
                color="gray"
              >
                {t(d.access === "write" ? "sharedWrite" : "sharedRead")}
              </InfoBadge>
            )}
            {own && d.shares > 0 && (
              <InfoBadge info={t("sharedOutInfo")} size="sm" variant="light" color="accent">
                {t("sharedOut", { count: d.shares })}
              </InfoBadge>
            )}
            {d.kind === "google_drive" && !googleFull && (
              <InfoBadge info={t("fileOnlyInfo")} size="sm" variant="light" color="gray">
                {t("fileOnly")}
              </InfoBadge>
            )}
          </div>
          <small className="block truncate text-[11px] text-muted">
            {t(`kinds.${d.kind}`)}
            {where && ` · ${where}`}
            {!own && d.owner_name && ` · ${t("sharedBy", { name: d.owner_name })}`}
          </small>
          {status !== "active" && (
            <small className="block text-[11px] text-red-600">{t(`help.${status}`)}</small>
          )}
        </div>
      </div>
      <div className="flex items-center gap-1">
        <Button
          size="xs"
          variant="light"
          color="accent"
          leftSection={<IconFolderOpen size={14} aria-hidden="true" />}
          onClick={() => openDrive(d.id)}
        >
          {t("browse")}
        </Button>
        {own && signedIn && status === "needs_sign_in" && (
          <Button
            size="xs"
            variant="default"
            leftSection={<IconLogin2 size={14} aria-hidden="true" />}
            loading={start.isPending}
            onClick={() =>
              start.mutate(
                { kind: d.kind, label: d.label, drive_id: d.id },
                { onSuccess: (r) => goToSignIn(r.url), onError: notify.error },
              )
            }
          >
            {t("signInAgain")}
          </Button>
        )}
        <Menu position="bottom-end" withinPortal>
          <Tooltip label={t("more", { name: d.label })}>
            <Menu.Target>
              <ActionIcon variant="subtle" color="gray" aria-label={t("more", { name: d.label })}>
                <IconDots size={16} aria-hidden="true" />
              </ActionIcon>
            </Menu.Target>
          </Tooltip>
          <Menu.Dropdown>
            <Menu.Item
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              onClick={() =>
                check.mutate(d.id, {
                  onSuccess: (r) =>
                    r.status === "active" ? notify.saved(t("checkOk")) : notify.warn(t(`help.${r.status}`)),
                  onError: notify.error,
                })
              }
            >
              {t("check")}
            </Menu.Item>
            {own && (
              <Menu.Item
                leftSection={<IconPencil size={14} aria-hidden="true" />}
                onClick={() => setRenaming(true)}
              >
                {t("rename")}
              </Menu.Item>
            )}
            {own && admin && (
              <Menu.Item
                leftSection={<IconShare size={14} aria-hidden="true" />}
                onClick={() => setSharing(true)}
              >
                {t("share.action")}
              </Menu.Item>
            )}
            {own && (
              <Menu.Item
                color="red"
                leftSection={<IconTrash size={14} aria-hidden="true" />}
                onClick={async () => {
                  if (
                    !(await confirmAction({
                      message: t("removeConfirm", { name: d.label }),
                      confirmLabel: t("remove"),
                    }))
                  )
                    return;
                  remove.mutate(d.id, {
                    onSuccess: (r) =>
                      signedIn && !r.revoked
                        ? notify.warn(t("removedNotRevoked", { service: t(`kinds.${d.kind}`) }))
                        : notify.saved(t("removed")),
                    onError: notify.error,
                  });
                }}
              >
                {t("remove")}
              </Menu.Item>
            )}
          </Menu.Dropdown>
        </Menu>
      </div>
      <FormModal opened={renaming} onClose={() => setRenaming(false)} title={t("rename")} size="md">
        <RenameForm drive={d} onDone={() => setRenaming(false)} />
      </FormModal>
      <FormModal
        opened={sharing}
        onClose={() => setSharing(false)}
        title={t("share.title", { name: d.label })}
      >
        <ShareForm drive={d} onDone={() => setSharing(false)} />
      </FormModal>
    </li>
  );
}

function RenameForm({ drive, onDone }: { drive: Drive; onDone: () => void }) {
  const t = useTranslations("drives");
  const tc = useTranslations();
  const notify = useNotify();
  const rename = useRenameDrive();
  const [label, setLabel] = useState(drive.label);
  const errs = fieldErrors(rename.error, tc);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("rename")}
      onSubmit={(e) => {
        e.preventDefault();
        rename.mutate(
          { id: drive.id, label: label.trim() },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("form.label")}
        value={label}
        maxLength={80}
        error={errs.label}
        onChange={(e) => setLabel(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!label.trim()} loading={rename.isPending}>
          {tc("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Server errors next to their fields, said for a drive where the general words are too vague. */
function useFormErrors(err: unknown) {
  const tc = useTranslations();
  const t = useTranslations("drives.form");
  const errs = fieldErrors(err, tc);
  if (err instanceof ApiError) {
    for (const f of err.fields) {
      if (f.code === "refused") errs[f.field] = t("refused");
      if (f.code === "not_allowed") errs[f.field] = t("notAllowed");
    }
  }
  return errs;
}

function PrivateSwitch({
  admin,
  checked,
  onChange,
  error,
}: {
  admin: boolean;
  checked: boolean;
  onChange: (v: boolean) => void;
  error?: string;
}) {
  const t = useTranslations("drives");
  return (
    <DisabledReason reason={admin ? null : t("form.privateAdminOnly")} className="flex">
      <Switch
        label={t("form.private")}
        description={t("form.privateHelp")}
        checked={checked}
        disabled={!admin}
        error={error}
        onChange={(e) => onChange(e.currentTarget.checked)}
      />
    </DisabledReason>
  );
}

function WebDavForm({ admin, onDone }: { admin: boolean; onDone: () => void }) {
  const t = useTranslations("drives");
  const notify = useNotify();
  const add = useAddWebDavDrive();
  const [f, setF] = useState({ label: "", url: "", username: "", password: "", allow_private: false });
  const errs = useFormErrors(add.error);
  const set = <K extends keyof typeof f>(k: K, v: (typeof f)[K]) => setF((x) => ({ ...x, [k]: v }));
  const ready = f.label.trim() && f.url.trim() && f.username.trim() && f.password;
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("kinds.webdav")}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(f, {
          onSuccess: () => {
            notify.saved(t("added"));
            onDone();
          },
          onError: (err) => {
            if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
          },
        });
      }}
    >
      <p className="m-0 text-xs text-muted">{t("form.webdavIntro")}</p>
      <TextInput
        data-autofocus
        label={t("form.label")}
        placeholder="Nextcloud"
        value={f.label}
        maxLength={80}
        error={errs.label}
        onChange={(e) => set("label", e.currentTarget.value)}
      />
      <TextInput
        label={t("form.url")}
        description={t("form.urlHelp")}
        placeholder="https://cloud.example.org/remote.php/dav/files/ada/"
        value={f.url}
        error={errs.url}
        onChange={(e) => set("url", e.currentTarget.value)}
      />
      <TextInput
        label={t("form.username")}
        value={f.username}
        autoComplete="off"
        error={errs.username}
        onChange={(e) => set("username", e.currentTarget.value)}
      />
      <PasswordInput
        label={t("form.password")}
        description={t("form.passwordHelp")}
        value={f.password}
        autoComplete="new-password"
        error={errs.password}
        onChange={(e) => set("password", e.currentTarget.value)}
      />
      <PrivateSwitch
        admin={admin}
        checked={f.allow_private}
        error={errs.allow_private}
        onChange={(v) => set("allow_private", v)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!ready} loading={add.isPending}>
          {t("form.connect")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function S3Form({ admin, onDone }: { admin: boolean; onDone: () => void }) {
  const t = useTranslations("drives");
  const notify = useNotify();
  const tc = useTranslations("common");
  const add = useAddS3Drive();
  const [f, setF] = useState({
    label: "",
    endpoint: "",
    region: "",
    bucket: "",
    prefix: "",
    path_style: false,
    access_key: "",
    secret_key: "",
    allow_private: false,
  });
  const errs = useFormErrors(add.error);
  const set = <K extends keyof typeof f>(k: K, v: (typeof f)[K]) => setF((x) => ({ ...x, [k]: v }));
  const ready =
    f.label.trim() &&
    f.endpoint.trim() &&
    f.region.trim() &&
    f.bucket.trim() &&
    f.access_key.trim() &&
    f.secret_key;
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("kinds.s3")}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(f, {
          onSuccess: () => {
            notify.saved(t("added"));
            onDone();
          },
          onError: (err) => {
            if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
          },
        });
      }}
    >
      <p className="m-0 text-xs text-muted">{t("form.s3Intro")}</p>
      <TextInput
        data-autofocus
        label={t("form.label")}
        value={f.label}
        maxLength={80}
        error={errs.label}
        onChange={(e) => set("label", e.currentTarget.value)}
      />
      <TextInput
        label={t("form.endpoint")}
        placeholder="https://s3.eu-west-3.amazonaws.com"
        value={f.endpoint}
        error={errs.endpoint}
        onChange={(e) => set("endpoint", e.currentTarget.value)}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <Select
          label={t("form.region")}
          description={tc("regionHelp")}
          placeholder="eu-west-3"
          data={regionOptions}
          creatable
          allowDeselect={false}
          value={f.region || null}
          error={errs.region}
          onChange={(region) => set("region", region ?? "")}
        />
        <TextInput
          label={t("form.bucket")}
          value={f.bucket}
          error={errs.bucket}
          onChange={(e) => set("bucket", e.currentTarget.value)}
        />
      </div>
      <TextInput
        label={t("form.prefix")}
        description={t("form.prefixHelp")}
        value={f.prefix}
        error={errs.prefix}
        onChange={(e) => set("prefix", e.currentTarget.value)}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          label={t("form.accessKey")}
          value={f.access_key}
          autoComplete="off"
          error={errs.access_key}
          onChange={(e) => set("access_key", e.currentTarget.value)}
        />
        <PasswordInput
          label={t("form.secretKey")}
          value={f.secret_key}
          autoComplete="new-password"
          error={errs.secret_key}
          onChange={(e) => set("secret_key", e.currentTarget.value)}
        />
      </div>
      <Switch
        label={t("form.pathStyle")}
        description={t("form.pathStyleHelp")}
        checked={f.path_style}
        onChange={(e) => set("path_style", e.currentTarget.checked)}
      />
      <PrivateSwitch
        admin={admin}
        checked={f.allow_private}
        error={errs.allow_private}
        onChange={(v) => set("allow_private", v)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!ready} loading={add.isPending}>
          {t("form.connect")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** An administrator shares their own drive with shared workspaces they belong to. */
function ShareForm({ drive, onDone }: { drive: Drive; onDone: () => void }) {
  const t = useTranslations("drives");
  const tc = useTranslations();
  const notify = useNotify();
  const me = useMe();
  const current = useDriveShares(drive.id, true);
  const save = useSetDriveShares();
  const [picked, setPicked] = useState<Record<string, { on: boolean; write: boolean }> | null>(null);
  const workspaces = (me.data?.workspaces ?? []).filter((w) => w.kind !== "personal");
  if (current.isLoading) return <ListSkeleton rows={2} />;
  const state =
    picked ??
    Object.fromEntries(
      (current.data ?? []).map((s) => [s.workspace_id, { on: true, write: s.can_write ?? false }]),
    );
  const set = (id: string, v: { on: boolean; write: boolean }) => setPicked({ ...state, [id]: v });
  const errs = fieldErrors(save.error, tc);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("share.title", { name: drive.label })}
      onSubmit={(e) => {
        e.preventDefault();
        const shares = Object.entries(state)
          .filter(([, v]) => v.on)
          .map(([workspace_id, v]) => ({ workspace_id, workspace_name: "", can_write: v.write }));
        save.mutate(
          { id: drive.id, shares },
          {
            onSuccess: () => {
              notify.saved(t("share.saved"));
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{t("share.intro")}</p>
      {workspaces.length === 0 ? (
        <Empty>{t("share.noWorkspace")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {workspaces.map((w) => {
            const v = state[w.id] ?? { on: false, write: false };
            return (
              <li
                key={w.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <Checkbox
                  label={w.name}
                  checked={v.on}
                  onChange={(e) => set(w.id, { ...v, on: e.currentTarget.checked })}
                />
                <DisabledReason reason={v.on ? null : t("share.pickFirst")}>
                  <Switch
                    size="xs"
                    label={t("share.canWrite")}
                    checked={v.write}
                    disabled={!v.on}
                    onChange={(e) => set(w.id, { ...v, write: e.currentTarget.checked })}
                  />
                </DisabledReason>
              </li>
            );
          })}
        </ul>
      )}
      {errs.workspaces && <p className="m-0 text-xs text-red-600">{errs.workspaces}</p>}
      <FormActions onCancel={onDone}>
        <SubmitButton
          disabled={workspaces.length === 0}
          reason={t("share.noWorkspace")}
          loading={save.isPending}
        >
          {tc("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
