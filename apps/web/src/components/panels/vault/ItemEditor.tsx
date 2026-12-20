"use client";

import {
  ActionIcon,
  Button,
  Checkbox,
  PasswordInput,
  SegmentedControl,
  TagsInput,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { IconWand } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCreateVaultItem, useMe, useUpdateVaultItem, type VaultItem, type VaultKind } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { generatePassword } from "@/lib/password";
import { DisabledReason } from "../../Explain";
import { useCurrentWorkspace, useWorkspaceLabel } from "../../WorkspaceIcon";
import { useNotify } from "../ui";
import { vaultKinds } from "./kinds";
import { Select } from "../../Select";
import { CountrySelect } from "../../CountrySelect";

function toDateInput(iso: string | null | undefined): string {
  return iso ? iso.slice(0, 10) : "";
}

function fromDateInput(d: string): string | null {
  return d ? new Date(`${d}T00:00:00`).toISOString() : null;
}

/** Creates an item, or edits one (secret fields left empty keep their value). */
export function ItemEditor({
  item,
  onDone,
  onCancel,
}: {
  item?: VaultItem;
  onDone: (id: string) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("vault");
  const tc = useTranslations();
  const notify = useNotify();
  const me = useMe();
  const create = useCreateVaultItem();
  const update = useUpdateVaultItem();
  const editing = item !== undefined;
  const [kind, setKind] = useState<VaultKind>((item?.kind as VaultKind | undefined) ?? "login");
  const [name, setName] = useState(item?.name ?? "");
  const [url, setUrl] = useState(item?.url ?? "");
  const [workspace, setWorkspace] = useState<string | null>(null);
  const [tags, setTags] = useState<string[]>(item?.tags ?? []);
  const [expires, setExpires] = useState(toDateInput(item?.expires_at));
  const [rotate, setRotate] = useState(toDateInput(item?.rotate_after));
  const [fields, setFields] = useState<Record<string, string>>({});
  const [dropCode, setDropCode] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});

  const writable = (me.data?.workspaces ?? []).filter((w) => w.role !== "viewer");
  const label = useWorkspaceLabel();
  // A new secret goes in the workspace open on this device when the person may write there.
  const current = useCurrentWorkspace();
  const fallback = writable.find((w) => w.id === current?.id)?.id ?? writable[0]?.id ?? null;
  const set = (k: string) => (v: string) => setFields((f) => ({ ...f, [k]: v }));
  const keep = editing ? t("editor.keep") : undefined;
  const pending = create.isPending || update.isPending;

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    setErrors({});
    const filled = Object.fromEntries(Object.entries(fields).filter(([, v]) => v.trim() !== ""));
    const onError = (err: unknown) => {
      const f = fieldErrors(err, tc);
      setErrors(f);
      if (Object.keys(f).length === 0) notify.error(err);
    };
    if (editing) {
      const changes: Record<string, string> = { ...filled };
      if (dropCode) changes.totp = "";
      update.mutate(
        {
          id: item.id,
          body: {
            name,
            tags,
            url: kind === "login" ? url || null : undefined,
            expires_at: fromDateInput(expires),
            rotate_after: fromDateInput(rotate),
            fields: Object.keys(changes).length > 0 ? changes : undefined,
          },
        },
        { onSuccess: (i) => onDone(i.id), onError },
      );
    } else {
      create.mutate(
        {
          kind,
          name,
          url: kind === "login" ? url || null : null,
          workspace_id: workspace ?? fallback,
          tags,
          fields: filled,
          expires_at: fromDateInput(expires),
          rotate_after: fromDateInput(rotate),
        },
        { onSuccess: (i) => onDone(i.id), onError },
      );
    }
  };

  const secret = (key: string, label: string, generator = false) => (
    <PasswordInput
      size="xs"
      label={label}
      description={keep}
      value={fields[key] ?? ""}
      onChange={(e) => set(key)(e.currentTarget.value)}
      error={errors[`fields.${key}`]}
      autoComplete="new-password"
      rightSectionWidth={generator ? 64 : undefined}
      rightSection={
        generator ? (
          <Tooltip label={t("editor.generate")}>
            <ActionIcon
              variant="subtle"
              size="sm"
              aria-label={t("editor.generate")}
              onClick={() => set(key)(generatePassword())}
              className="me-7"
            >
              <IconWand size={14} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        ) : undefined
      }
    />
  );
  const notes = (
    <Textarea
      size="xs"
      label={t("fields.notes")}
      description={keep}
      autosize
      minRows={2}
      maxRows={6}
      value={fields.notes ?? ""}
      onChange={(e) => set("notes")(e.currentTarget.value)}
      error={errors["fields.notes"]}
    />
  );

  return (
    <form
      onSubmit={submit}
      className="flex flex-col gap-4"
      aria-label={editing ? t("editor.edit") : t("editor.new")}
    >
      <h3 className="m-0 text-[15px] font-semibold">{editing ? t("editor.edit") : t("editor.new")}</h3>
      {!editing && (
        <SegmentedControl
          size="xs"
          value={kind}
          onChange={(v) => {
            setKind(v as VaultKind);
            setFields({});
            setErrors({});
          }}
          aria-label={t("editor.kind")}
          data={vaultKinds.map((k) => ({ value: k, label: t(`kinds.${k}`) }))}
        />
      )}
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          size="xs"
          label={t("fields.name")}
          required
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          error={errors.name}
        />
        {kind === "login" && (
          <TextInput
            size="xs"
            label={t("fields.url")}
            placeholder="https://"
            value={url}
            onChange={(e) => setUrl(e.currentTarget.value)}
            error={errors.url}
          />
        )}
        {!editing && writable.length > 1 && (
          <Select
            size="xs"
            label={t("editor.workspace")}
            description={t("editor.workspaceHelp")}
            data={writable.map((w) => ({ value: w.id, label: label(w) }))}
            value={workspace ?? fallback}
            allowDeselect={false}
            onChange={setWorkspace}
            error={errors.workspace_id}
          />
        )}
      </div>

      {kind === "login" && (
        <div className="grid gap-3 sm:grid-cols-2">
          <TextInput
            size="xs"
            label={t("fields.username")}
            description={keep}
            value={fields.username ?? ""}
            onChange={(e) => set("username")(e.currentTarget.value)}
            error={errors["fields.username"]}
            autoComplete="off"
          />
          {secret("password", t("fields.password"), true)}
          <DisabledReason className="block" reason={dropCode ? t("editor.codeDropping") : null}>
            <TextInput
              size="xs"
              label={t("fields.totp")}
              description={editing && item.has_totp ? t("editor.keep") : t("editor.totpHelp")}
              value={fields.totp ?? ""}
              onChange={(e) => set("totp")(e.currentTarget.value)}
              error={errors["fields.totp"]}
              autoComplete="off"
              disabled={dropCode}
            />
          </DisabledReason>
          {editing && item.has_totp && (
            <Checkbox
              className="self-end"
              size="xs"
              label={t("editor.dropCode")}
              checked={dropCode}
              onChange={(e) => setDropCode(e.currentTarget.checked)}
            />
          )}
        </div>
      )}
      {kind === "api_key" && secret("key", t("fields.key"))}
      {kind === "note" && (
        <Textarea
          size="xs"
          label={t("fields.text")}
          description={keep}
          required={!editing}
          autosize
          minRows={4}
          maxRows={12}
          value={fields.text ?? ""}
          onChange={(e) => set("text")(e.currentTarget.value)}
          error={errors["fields.text"]}
        />
      )}
      {kind === "totp" && (
        <TextInput
          size="xs"
          label={t("fields.secret")}
          description={editing ? t("editor.keep") : t("editor.totpHelp")}
          required={!editing}
          value={fields.secret ?? ""}
          onChange={(e) => set("secret")(e.currentTarget.value)}
          error={errors["fields.secret"]}
          autoComplete="off"
        />
      )}
      {kind === "card" && (
        <div className="grid gap-3 sm:grid-cols-2">
          {secret("number", t("fields.number"))}
          <div className="grid grid-cols-2 gap-3">
            <TextInput
              size="xs"
              label={t("fields.expiry")}
              description={keep}
              placeholder={t("editor.expiryPlaceholder")}
              value={fields.expiry ?? ""}
              onChange={(e) => set("expiry")(e.currentTarget.value)}
              error={errors["fields.expiry"]}
              autoComplete="off"
            />
            {secret("cvc", t("fields.cvc"))}
          </div>
          {(["holder", "address_line1", "address_line2", "city", "postal_code", "region"] as const).map(
            (k) => (
              <TextInput
                key={k}
                size="xs"
                label={t(`fields.${k}`)}
                description={keep}
                value={fields[k] ?? ""}
                onChange={(e) => set(k)(e.currentTarget.value)}
                error={errors[`fields.${k}`]}
                autoComplete="off"
              />
            ),
          )}
          <CountrySelect
            size="xs"
            label={t("fields.country")}
            description={keep}
            value={fields.country ?? ""}
            onChange={set("country")}
            error={errors["fields.country"]}
          />
          <p className="m-0 text-xs text-muted sm:col-span-2">{t("editor.cardHelp")}</p>
        </div>
      )}
      {kind !== "note" && notes}

      <div className="grid gap-3 sm:grid-cols-3">
        <TagsInput size="xs" label={t("fields.tags")} value={tags} onChange={setTags} error={errors.tags} />
        <TextInput
          size="xs"
          type="date"
          label={t("fields.expires")}
          value={expires}
          onChange={(e) => setExpires(e.currentTarget.value)}
          error={errors.expires_at}
        />
        <TextInput
          size="xs"
          type="date"
          label={t("fields.rotate")}
          value={rotate}
          onChange={(e) => setRotate(e.currentTarget.value)}
          error={errors.rotate_after}
        />
      </div>
      <div className="flex justify-end gap-2">
        <Button size="xs" variant="default" onClick={onCancel}>
          {tc("common.cancel")}
        </Button>
        <Button size="xs" type="submit" loading={pending}>
          {t("editor.save")}
        </Button>
      </div>
    </form>
  );
}
