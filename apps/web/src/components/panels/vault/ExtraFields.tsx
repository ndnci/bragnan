"use client";

import { ActionIcon, Button, Input, PasswordInput, Textarea, TextInput, Tooltip } from "@mantine/core";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId } from "react";
import { newRow, type ExtraRow } from "@/lib/vaultExtra";
import { Explained } from "../../Explain";

/** The fields a person adds to an item, under names of their own (ADR-0273). */
export function ExtraFields({
  rows,
  errors,
  onChange,
}: {
  rows: ExtraRow[];
  /** By `extra.<line>.label` and `extra.<line>.value`. */
  errors: Record<string, string>;
  onChange: (rows: ExtraRow[]) => void;
}) {
  const t = useTranslations("vault.extra");
  const tv = useTranslations("vault");
  const tk = useTranslations("apis.key");
  const tips = useTranslations("tips");
  const title = useId();
  const set = (at: number, change: Partial<ExtraRow>) =>
    onChange(rows.map((r, i) => (i === at ? { ...r, ...change } : r)));
  return (
    <div role="group" aria-labelledby={title} className="flex flex-col gap-3">
      <div>
        <p id={title} className="m-0 text-xs font-medium">
          {t("title")}
        </p>
        <Input.Description size="xs">{t("intro")}</Input.Description>
      </div>
      {rows.map((row, i) => {
        const value = {
          size: "xs",
          label: t("value"),
          description: row.kept ? tv("editor.keep") : undefined,
          value: row.value,
          error: errors[`extra.${i}.value`],
          className: "min-w-0 flex-[2] basis-52",
          autoComplete: "off",
          spellCheck: false,
        } as const;
        return (
          <div key={row.key} className="flex flex-wrap items-end gap-2" data-testid="vault-extra-row">
            <TextInput
              size="xs"
              className="min-w-0 flex-1 basis-36"
              label={tv("fields.name")}
              description={row.kept ? "\u00a0" : undefined}
              placeholder={tk("clientSecret")}
              value={row.label}
              error={errors[`extra.${i}.label`]}
              autoComplete="off"
              onChange={(e) => set(i, { label: e.currentTarget.value })}
            />
            <div className="flex min-w-0 flex-[2] basis-60 items-end gap-1">
              {row.value.includes("\n") ? (
                <Textarea
                  {...value}
                  autosize
                  minRows={2}
                  maxRows={8}
                  onChange={(e) => set(i, { value: e.currentTarget.value })}
                />
              ) : (
                <PasswordInput
                  {...value}
                  autoComplete="new-password"
                  onChange={(e) => set(i, { value: e.currentTarget.value })}
                  // A field of one line would join the lines of a private key, which no service accepts.
                  onPaste={(e) => {
                    const pasted = e.clipboardData.getData("text").replace(/\r\n?/g, "\n").trim();
                    if (!pasted.includes("\n")) return;
                    e.preventDefault();
                    set(i, { value: pasted });
                  }}
                />
              )}
              <Tooltip label={t("remove")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size={30}
                  aria-label={row.label.trim() ? `${t("remove")} (${row.label.trim()})` : t("remove")}
                  onClick={() => onChange(rows.filter((_, x) => x !== i))}
                >
                  <IconTrash size={14} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </div>
          </div>
        );
      })}
      {errors.extra && <Input.Error>{errors.extra}</Input.Error>}
      <Explained info={tips("vaultAddField")}>
        <Button
          size="compact-xs"
          variant="default"
          className="self-start"
          leftSection={<IconPlus size={13} aria-hidden="true" />}
          onClick={() => onChange([...rows, newRow()])}
        >
          {t("add")}
        </Button>
      </Explained>
    </div>
  );
}
