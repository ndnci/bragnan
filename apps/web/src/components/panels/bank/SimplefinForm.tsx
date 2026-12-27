"use client";

import { Button, PasswordInput, TextInput } from "@mantine/core";
import { IconExternalLink } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { ApiError } from "@bragnan/sdk";
import { useConnectSimplefin, type BankSource } from "@/lib/api";
import { SubmitButton } from "../../Explain";
import { FormActions } from "../../FormModal";
import { useNotify } from "../ui";
import { useBankErrors } from "./words";

/** A bank of the United States or Canada: the person makes a token at SimpleFIN, which works once. */
export function SimplefinForm({
  site,
  source,
  onClose,
}: {
  site: string;
  /** One whose access was taken back: the new token takes its place. */
  source?: BankSource;
  onClose: () => void;
}) {
  const t = useTranslations("bank");
  const notify = useNotify();
  const connect = useConnectSimplefin();
  const errs = useBankErrors(connect.error);
  const [token, setToken] = useState("");
  const [label, setLabel] = useState(source?.label ?? "");
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        connect.mutate(
          { token: token.trim(), label: label.trim(), source_id: source?.id },
          {
            onSuccess: () => {
              notify.saved(t("connected"));
              onClose();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{t("simplefin.intro")}</p>
      <Button
        component="a"
        href={site}
        target="_blank"
        rel="noopener noreferrer"
        size="xs"
        variant="default"
        className="self-start"
        leftSection={<IconExternalLink size={14} aria-hidden="true" />}
      >
        {t("simplefin.open")}
      </Button>
      <PasswordInput
        label={t("simplefin.token")}
        description={t("simplefin.tokenHint")}
        required
        autoComplete="off"
        value={token}
        error={errs.token}
        onChange={(e) => setToken(e.currentTarget.value)}
      />
      {!source && (
        <TextInput
          label={t("label")}
          description={t("labelHint")}
          placeholder="SimpleFIN"
          maxLength={80}
          value={label}
          error={errs.label}
          onChange={(e) => setLabel(e.currentTarget.value)}
        />
      )}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={connect.isPending} disabled={!token.trim()}>
          {t("connect")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
