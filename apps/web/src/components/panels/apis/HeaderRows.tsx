"use client";

import { ActionIcon, Button, Input, TextInput, Tooltip } from "@mantine/core";
import { IconKey, IconPlus, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { Select } from "@/components/Select";
import { asksForVault, type HeaderRow } from "@/lib/apiHeaders";
import type { Option } from "@/lib/options";

const empty: HeaderRow = { name: "", value: "", item: null };

/** The headers sent with every call. `@` in a value takes it from the vault: only which item is kept. */
export function HeaderRows({
  rows,
  vault,
  error,
  onChange,
}: {
  rows: HeaderRow[];
  /** What a value can be taken from. */
  vault: Option[];
  error?: string;
  onChange: (rows: HeaderRow[]) => void;
}) {
  const t = useTranslations("apis");
  const label = useId();
  const shown = rows.length ? rows : [empty];
  const set = (at: number, row: HeaderRow) => onChange(shown.map((r, i) => (i === at ? row : r)));
  return (
    <div role="group" aria-labelledby={label} className="flex flex-col gap-2">
      <div>
        <p id={label} className="m-0 text-sm font-medium">
          {t("headers")}
        </p>
        <Input.Description>{t("headersHint")}</Input.Description>
      </div>
      {shown.map((row, i) => (
        <Row
          key={i}
          row={row}
          vault={vault}
          onChange={(next) => set(i, next)}
          onRemove={rows.length ? () => onChange(rows.filter((_, x) => x !== i)) : undefined}
        />
      ))}
      {error && <Input.Error>{error}</Input.Error>}
      <Button
        size="compact-sm"
        variant="default"
        className="self-start"
        leftSection={<IconPlus size={14} aria-hidden="true" />}
        onClick={() => onChange([...shown, empty])}
      >
        {t("addHeader")}
      </Button>
    </div>
  );
}

function Row({
  row,
  vault,
  onChange,
  onRemove,
}: {
  row: HeaderRow;
  vault: Option[];
  onChange: (row: HeaderRow) => void;
  onRemove?: () => void;
}) {
  const t = useTranslations("apis");
  /** The list of the vault was asked for, and nothing is chosen yet. */
  const [picking, setPicking] = useState(false);
  const name = row.name.trim();
  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-start gap-2">
        <TextInput
          className="min-w-0 flex-1 basis-32"
          classNames={{ input: "font-mono" }}
          aria-label={t("headerName")}
          placeholder="X-Version"
          spellCheck={false}
          autoComplete="off"
          value={row.name}
          onChange={(e) => onChange({ ...row, name: e.currentTarget.value })}
        />
        <div className="flex min-w-0 flex-[2] basis-52 items-start gap-1">
          {row.item || picking ? (
            <Select
              className="min-w-0 flex-1"
              aria-label={t("headerValue")}
              placeholder={t("key.choose")}
              nothingFoundMessage={t("key.noItem")}
              clearable
              allowDeselect={false}
              startOpen={picking}
              onClosed={() => setPicking(false)}
              value={row.item}
              onChange={(item) => onChange({ ...row, item })}
              data={vault}
            />
          ) : (
            <>
              <TextInput
                className="min-w-0 flex-1"
                classNames={{ input: "font-mono" }}
                aria-label={t("headerValue")}
                placeholder={t("headerValueHint")}
                spellCheck={false}
                autoComplete="off"
                value={row.value}
                onChange={(e) => {
                  const value = e.currentTarget.value;
                  const asks = asksForVault(value);
                  onChange({ ...row, value: asks ? value.slice(0, -1) : value });
                  if (asks) setPicking(true);
                }}
              />
              <Tooltip label={t("key.vault")}>
                <ActionIcon
                  variant="default"
                  size={36}
                  aria-label={t("key.vault")}
                  onClick={() => setPicking(true)}
                >
                  <IconKey size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </>
          )}
          {onRemove && (
            <Tooltip label={t("removeHeader")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                size={36}
                aria-label={t("removeHeader")}
                onClick={onRemove}
              >
                <IconTrash size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          )}
        </div>
      </div>
      {row.item && name && (
        <p className="m-0 text-xs text-muted">
          {t("sentLike")} <code className="text-ink">{`${name}: ${row.value}••••`}</code>
        </p>
      )}
    </div>
  );
}
