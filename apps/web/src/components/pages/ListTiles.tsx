"use client";

import { ActionIcon, Checkbox, Radio, TextInput, Tooltip } from "@mantine/core";
import { IconPlus, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  counted,
  ITEM_WORDS,
  listed,
  MOST_ITEMS,
  type Listed,
  type Mark,
  type TileConfig,
} from "@bragnan/client/pages";
import { mayChange, useChangeItem, type ItemChange, type Page, type PageTile } from "@/lib/pages";
import { useNotify } from "../panels/ui";

/** What there is to do or to bring: each line is ticked, added and taken away here (ADR-0288). */
export function ChecklistTile({ page, tile, config }: { page: Page; tile: PageTile; config: TileConfig }) {
  const change = useChangeItem(page.id);
  const notify = useNotify();
  const does = (body: Omit<ItemChange, "tile">) =>
    change.mutate({ tile: tile.id, ...body }, { onError: notify.error });
  return (
    <Checklist
      config={config}
      marks={tile.marks}
      onTick={mayChange(page) ? (item, on) => does({ item, on }) : undefined}
      onRemove={(item) => does({ item, remove: true })}
      onAdd={(add) => does({ add })}
    />
  );
}

/** The list alone; without `onTick`, it is only read. */
export function Checklist({
  config,
  marks,
  onTick,
  onRemove,
  onAdd,
}: {
  config: TileConfig;
  marks?: readonly Mark[];
  onTick?: (item: string, on: boolean) => void;
  onRemove?: (item: string) => void;
  onAdd?: (words: string) => void;
}) {
  const t = useTranslations("pages.checklist");
  const { left, done } = listed(config, marks);
  const [typed, setTyped] = useState("");
  const full = left.length + done.length >= MOST_ITEMS;
  const line = (i: Listed, ticked: boolean) => (
    <li key={i.id} className="flex items-start gap-1">
      <Checkbox
        className="min-w-0 flex-1"
        size="sm"
        checked={ticked}
        readOnly={!onTick}
        label={
          <span dir="auto" className={ticked ? "text-muted line-through" : undefined}>
            {i.text}
          </span>
        }
        description={ticked && i.by ? t("by", { name: i.by }) : undefined}
        styles={{ label: { overflowWrap: "anywhere" } }}
        onChange={(e) => onTick?.(i.id, e.currentTarget.checked)}
      />
      {onTick && onRemove && (
        <Tooltip label={t("remove", { name: i.text })} multiline maw={280}>
          <ActionIcon
            variant="subtle"
            color="gray"
            size={24}
            className="opacity-60 hover:opacity-100 focus-visible:opacity-100"
            aria-label={t("remove", { name: i.text })}
            onClick={() => onRemove(i.id)}
          >
            <IconX size={14} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
    </li>
  );
  const add = () => {
    const words = typed.trim();
    if (!words || !onAdd) return;
    onAdd(words);
    setTyped("");
  };
  return (
    <div className="flex flex-col gap-2.5 pt-1">
      {left.length + done.length === 0 && <p className="m-0 text-sm text-muted">{t("none")}</p>}
      {left.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">{left.map((i) => line(i, false))}</ul>
      )}
      {onTick && onAdd && full && <p className="m-0 text-xs text-muted">{t("full", { max: MOST_ITEMS })}</p>}
      {onTick && onAdd && !full && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <TextInput
            size="xs"
            aria-label={t("add")}
            placeholder={t("add")}
            maxLength={ITEM_WORDS}
            value={typed}
            onChange={(e) => setTyped(e.currentTarget.value)}
            rightSection={
              typed.trim() ? (
                <Tooltip label={t("add")}>
                  <ActionIcon type="submit" variant="subtle" size={24} aria-label={t("add")}>
                    <IconPlus size={15} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
              ) : undefined
            }
          />
        </form>
      )}
      {done.length > 0 && (
        <>
          <p className="m-0 text-xs font-medium text-muted">{t("done", { count: done.length })}</p>
          <ul className="m-0 flex list-none flex-col gap-2 p-0">{done.map((i) => line(i, true))}</ul>
        </>
      )}
    </div>
  );
}

/** A question and its votes. Whoever sees the page votes for themselves, and everyone sees who chose what. */
export function PollTile({ page, tile, config }: { page: Page; tile: PageTile; config: TileConfig }) {
  const t = useTranslations("pages.poll");
  const change = useChangeItem(page.id);
  const notify = useNotify();
  const { choices, votes } = counted(config, tile.marks);
  const Choice = config.many ? Checkbox : Radio;
  const vote = (item: string, on: boolean) =>
    change.mutate({ tile: tile.id, item, on }, { onError: notify.error });
  return (
    <fieldset className="m-0 flex flex-col gap-2.5 border-0 p-0 pt-1">
      <legend className="mb-2 p-0 text-[15px] font-medium [overflow-wrap:anywhere]" dir="auto">
        {config.text}
      </legend>
      {choices.map((c) => {
        const names = [...(c.mine ? [t("you")] : []), ...c.names].join(", ");
        return (
          <div key={c.id} className="flex flex-col gap-1">
            <div className="flex items-start gap-2">
              <Choice
                className="min-w-0 flex-1"
                size="sm"
                name={tile.id}
                checked={c.mine}
                label={<span dir="auto">{c.text}</span>}
                styles={{ label: { overflowWrap: "anywhere" } }}
                // A radio button that is chosen says nothing when it is pressed again: that takes the vote back.
                onClick={() => {
                  if (!config.many && c.mine) vote(c.id, false);
                }}
                onChange={() => {
                  if (config.many || !c.mine) vote(c.id, !c.mine);
                }}
              />
              <span className="text-sm tabular-nums text-muted">{c.votes}</span>
            </div>
            <div className="page-vote" aria-hidden="true">
              <span style={{ width: `${c.share * 100}%` }} />
            </div>
            {names && (
              <span className="text-xs text-muted [overflow-wrap:anywhere]" dir="auto">
                {names}
              </span>
            )}
          </div>
        );
      })}
      <p className="m-0 text-xs text-muted">{t("votes", { count: votes })}</p>
    </fieldset>
  );
}
