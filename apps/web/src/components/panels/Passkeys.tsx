"use client";

import { Button, PasswordInput, TextInput } from "@mantine/core";
import { passkeysSupported } from "@bragnan/sdk";
import { IconKey } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, useSyncExternalStore, type FormEvent } from "react";
import { useAddPasskey, usePasskeys, useRemovePasskey } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { DisabledReason, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNoPasswordNote } from "./PasswordSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const noopSubscribe = () => () => {};

/** Passkeys: sign in with a fingerprint, face or device PIN instead of the password (B-010). */
export function Passkeys() {
  const t = useTranslations("passkeys");
  const tc = useTranslations();
  const format = useFormatter();
  const supported = useSyncExternalStore(noopSubscribe, passkeysSupported, () => true);
  const list = usePasskeys();
  const sure = useSure();
  const remove = useRemovePasskey();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  const date = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });

  return (
    <Card
      id="passkeys"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={supported ? null : t("unsupported")}>
          <Button
            size="xs"
            disabled={!supported}
            leftSection={<IconKey size={14} aria-hidden="true" />}
            onClick={() => setAdding(true)}
          >
            {t("add")}
          </Button>
        </DisabledReason>
      }
    >
      {list.isLoading ? (
        <ListSkeleton />
      ) : list.data?.length ? (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("list")}>
          {list.data.map((p) => (
            <li key={p.id} className="flex flex-wrap items-center justify-between gap-2 py-1">
              <span className="min-w-0 text-sm">
                <span className="break-all font-medium">{p.name}</span>{" "}
                <span className="text-muted">
                  {t(p.synced ? "synced" : "thisDevice")} · {t("addedOn", { date: date(p.created_at) })}
                  {p.last_used_at && ` · ${t("lastUsed", { date: date(p.last_used_at) })}`}
                </span>
              </span>
              <Button
                size="compact-xs"
                variant="subtle"
                color="red"
                aria-label={t("removeNamed", { name: p.name })}
                loading={remove.isPending && remove.variables === p.id}
                onClick={() =>
                  void sure("passkey", { name: p.name }, () =>
                    remove.mutate(p.id, {
                      onSuccess: () => notify.saved(t("removed")),
                      onError: (e) => notify.warn(errorMessage(e, tc)),
                    }),
                  )
                }
              >
                {t("remove")}
              </Button>
            </li>
          ))}
        </ul>
      ) : (
        <Empty>{t("none")}</Empty>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")}>
        <AddForm onDone={() => setAdding(false)} />
      </FormModal>
    </Card>
  );
}

function AddForm({ onDone }: { onDone: () => void }) {
  const noPassword = useNoPasswordNote();
  const t = useTranslations("passkeys");
  const tc = useTranslations();
  const add = useAddPasskey();
  const notify = useNotify();
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const errs = fieldErrors(add.error, tc);
  // The browser's own dialog was closed, timed out or refused.
  const browserError = add.error instanceof DOMException;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    add.mutate(
      { password, name },
      {
        onSuccess: () => {
          notify.saved(t("added"));
          onDone();
        },
      },
    );
  };
  const error =
    errs.password ?? (browserError ? t("cancelled") : add.error ? errorMessage(add.error, tc) : undefined);
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("add")}>
      <TextInput
        data-autofocus
        label={t("name")}
        description={t("nameHelp")}
        maxLength={120}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <PasswordInput
        label={t("password")}
        description={noPassword ?? t("passwordHelp")}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={error}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton loading={add.isPending} disabled={!password}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
