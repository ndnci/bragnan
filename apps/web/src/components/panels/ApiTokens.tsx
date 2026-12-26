"use client";

import { Button, CopyButton, PasswordInput, SegmentedControl, TextInput } from "@mantine/core";
import { IconCheck, IconCopy, IconKey } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useApiTokens, useCreateApiToken, useRevokeApiToken } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNoPasswordNote } from "./PasswordSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

const LIFETIMES = ["7", "30", "90", "180", "366"] as const;

/** Personal API tokens for scripts and other programs (C-004). */
export function ApiTokens() {
  const t = useTranslations("apiTokens");
  const tc = useTranslations();
  const format = useFormatter();
  const list = useApiTokens();
  const sure = useSure();
  const revoke = useRevokeApiToken();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  const [created, setCreated] = useState<{ name: string; token: string } | null>(null);
  const date = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });

  return (
    <Card
      id="api-tokens"
      title={t("title")}
      intro={t("intro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconKey size={14} aria-hidden="true" />}
          onClick={() => {
            setCreated(null);
            setAdding(true);
          }}
        >
          {t("create")}
        </Button>
      }
    >
      {list.isLoading ? (
        <ListSkeleton />
      ) : list.data?.length ? (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("list")}>
          {list.data.map((k) => (
            <li key={k.id} className="flex flex-wrap items-center justify-between gap-2 py-1">
              <span className="min-w-0 text-sm">
                <span className="break-all font-medium">{k.name}</span>{" "}
                <code className="text-xs text-muted">bgk_{k.hint}…</code>{" "}
                <span className="text-muted">
                  {t(k.access === "full" ? "accessFull" : "accessRead")} ·{" "}
                  {t("expires", { date: date(k.expires_at) })}
                  {k.last_used_at && ` · ${t("lastUsed", { date: date(k.last_used_at) })}`}
                </span>
              </span>
              <Button
                size="compact-xs"
                variant="subtle"
                color="red"
                aria-label={t("revokeNamed", { name: k.name })}
                loading={revoke.isPending && revoke.variables === k.id}
                onClick={() =>
                  void sure("apiToken", { name: k.name }, () =>
                    revoke.mutate(k.id, {
                      onSuccess: () => notify.saved(t("revoked")),
                      onError: (e) => notify.warn(errorMessage(e, tc)),
                    }),
                  )
                }
              >
                {t("revoke")}
              </Button>
            </li>
          ))}
        </ul>
      ) : (
        <Empty>{t("none")}</Empty>
      )}
      <FormModal
        opened={adding}
        onClose={() => setAdding(false)}
        title={t("create")}
        guarded={created !== null}
      >
        {created ? (
          <Created name={created.name} token={created.token} onDone={() => setAdding(false)} />
        ) : (
          <CreateForm
            onCancel={() => setAdding(false)}
            onCreated={(name, token) => setCreated({ name, token })}
          />
        )}
      </FormModal>
    </Card>
  );
}

/** The new token, shown this one time. */
function Created({ name, token, onDone }: { name: string; token: string; onDone: () => void }) {
  const t = useTranslations("apiTokens");
  return (
    <div className="flex flex-col gap-3" role="status">
      <b className="text-sm">{t("createdTitle", { name })}</b>
      <p className="m-0 text-sm text-muted">{t("createdHelp")}</p>
      <div className="flex items-center gap-2">
        <code
          data-testid="api-token"
          className="min-w-0 flex-1 break-all rounded-md bg-surface px-2 py-1 text-xs"
        >
          {token}
        </code>
        <CopyButton value={token}>
          {({ copied, copy }) => (
            <Button
              size="compact-xs"
              variant="default"
              leftSection={copied ? <IconCheck size={12} /> : <IconCopy size={12} />}
              onClick={copy}
            >
              {copied ? t("copied") : t("copy")}
            </Button>
          )}
        </CopyButton>
      </div>
      <Button className="self-end" onClick={onDone}>
        {t("done")}
      </Button>
    </div>
  );
}

function CreateForm({
  onCancel,
  onCreated,
}: {
  onCancel: () => void;
  onCreated: (name: string, token: string) => void;
}) {
  const noPassword = useNoPasswordNote();
  const t = useTranslations("apiTokens");
  const tc = useTranslations();
  const create = useCreateApiToken();
  const [name, setName] = useState("");
  const [access, setAccess] = useState<"read" | "full">("read");
  const [days, setDays] = useState<string>("90");
  const [password, setPassword] = useState("");
  const errs = fieldErrors(create.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate(
      { name, access, expires_in_days: Number(days), password },
      { onSuccess: (r) => onCreated(r.name, r.token) },
    );
  };
  const other = create.error && !errs.password && !errs.name ? errorMessage(create.error, tc) : undefined;
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("create")}>
      <TextInput
        data-autofocus
        label={t("name")}
        description={t("nameHelp")}
        required
        maxLength={120}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={errs.name}
      />
      <div className="flex flex-col gap-1">
        <span className="text-xs font-medium" id="api-token-access">
          {t("access")}
        </span>
        <SegmentedControl
          className="self-start"
          aria-labelledby="api-token-access"
          value={access}
          onChange={(v) => setAccess(v as "read" | "full")}
          data={[
            { value: "read", label: t("accessRead") },
            { value: "full", label: t("accessFull") },
          ]}
        />
        <span className="text-xs text-muted">
          {t(access === "full" ? "accessFullHelp" : "accessReadHelp")}
        </span>
      </div>
      <Select
        label={t("lifetime")}
        allowDeselect={false}
        value={days}
        onChange={(v) => v && setDays(v)}
        data={LIFETIMES.map((d) => ({ value: d, label: t("days", { count: Number(d) }) }))}
      />
      <PasswordInput
        label={t("password")}
        description={noPassword}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password ?? other}
      />
      <FormActions onCancel={onCancel}>
        <SubmitButton loading={create.isPending} disabled={!password || !name.trim()}>
          {t("createShort")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
