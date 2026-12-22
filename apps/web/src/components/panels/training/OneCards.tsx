"use client";

import { Button, TextInput } from "@mantine/core";
import { IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { DisabledReason, SubmitButton } from "@/components/Explain";
import { Card, useNotify } from "../ui";

type Asked = { onError: (e: unknown) => void; onSuccess: () => void };

/** The name of something trained, on its page. */
export function RenameCard({
  id,
  name: now,
  loading,
  onRename,
}: {
  id: string;
  name: string;
  loading: boolean;
  onRename: (name: string, then: Asked) => void;
}) {
  const t = useTranslations("training");
  const tc = useTranslations("common");
  const notify = useNotify();
  const [name, setName] = useState(now);
  return (
    <Card id={id} title={t("rename")}>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          onRename(name.trim(), { onError: notify.error, onSuccess: () => notify.saved() });
        }}
      >
        <TextInput
          className="min-w-0 flex-1"
          maxLength={120}
          aria-label={t("form.name")}
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <SubmitButton
          variant="default"
          loading={loading}
          disabled={!name.trim() || name.trim() === now}
          reason={t("renameFirst")}
        >
          {tc("save")}
        </SubmitButton>
      </form>
    </Card>
  );
}

/** Deleting it, after saying what stays. */
export function DeleteCard({
  id,
  title,
  intro,
  confirm,
  label,
  reason,
  loading,
  onDelete,
}: {
  id: string;
  title: string;
  intro: string;
  confirm: string;
  label: string;
  /** Why it cannot be deleted now. */
  reason?: string | null;
  loading: boolean;
  onDelete: (then: Pick<Asked, "onError">) => void;
}) {
  const notify = useNotify();
  return (
    <Card
      id={id}
      title={title}
      intro={intro}
      actions={
        <DisabledReason reason={reason ?? null}>
          <Button
            size="compact-sm"
            variant="default"
            color="red"
            disabled={!!reason}
            loading={loading}
            leftSection={<IconTrash size={14} aria-hidden="true" />}
            onClick={async () => {
              if (await confirmAction({ message: confirm, confirmLabel: label }))
                onDelete({ onError: notify.error });
            }}
          >
            {label}
          </Button>
        </DisabledReason>
      }
    />
  );
}
