"use client";

import {
  ActionIcon,
  Button,
  Input,
  NumberInput,
  SegmentedControl,
  Switch,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { IconFolder, IconPlus, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, useState } from "react";
import {
  ACTS,
  ITEM_WORDS,
  linesOf,
  MOST_BUTTONS,
  MOST_ITEMS,
  MOST_OPTIONS,
  WAYS,
  type Act,
  type TileButton,
  type TileConfig,
} from "@bragnan/client/pages";
import { useAutomations, useFolders } from "@/lib/api";
import { usePages, type Page } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { Explained } from "../Explain";
import { MultiSelect, Select } from "../Select";
import { ACT_ICONS } from "./ButtonsTile";
import { usePageData } from "./data";
import { useOptions } from "./FollowFields";
import { Places, ValueInput } from "./ValueInput";

/** What a map shows: places of its own, those of the data of the page, the way between them, and where each person is. */
export function MapFields({
  config,
  errors,
  onChange,
}: {
  page: Page;
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.map");
  const td = useTranslations("pages.data");
  const shared = useOptions(["place", "places"]);
  return (
    <>
      <Places
        label={t("places")}
        places={config.places ?? []}
        error={errors.places}
        onChange={(places) => onChange({ ...config, places: places.length ? places : undefined })}
      />
      {(shared.length > 0 || !!config.values?.length) && (
        <MultiSelect
          label={t("shared")}
          description={t("sharedAbout")}
          placeholder={config.values?.length ? undefined : td("choose")}
          value={config.values ?? []}
          error={errors.values}
          data={shared}
          onChange={(values) => onChange({ ...config, values: values.length ? values : undefined })}
        />
      )}
      <Select
        label={t("way")}
        description={t("wayAbout")}
        allowDeselect={false}
        value={config.way ?? "none"}
        error={errors.way}
        data={(["none", ...WAYS] as const).map((w) => ({ value: w, label: t(`ways.${w}`) }))}
        onChange={(w) => onChange({ ...config, way: WAYS.find((x) => x === w) })}
      />
      <Switch
        label={t("me")}
        description={t("meAbout")}
        checked={!!config.me}
        onChange={(e) => onChange({ ...config, me: e.currentTarget.checked || undefined })}
      />
    </>
  );
}

/** The lines of a checklist, or the question of a poll and its choices, one per line. */
export function LinesField({
  kind,
  config,
  errors,
  onChange,
}: {
  kind: "checklist" | "poll";
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const tc = useTranslations("pages.checklist");
  const tp = useTranslations("pages.poll");
  const tl = useTranslations("pages.lines");
  const poll = kind === "poll";
  // The names of the lines that were there when the form was opened: what is typed is compared with them.
  const [was] = useState(config.items);
  const [text, setText] = useState((config.items ?? []).map((i) => i.text).join("\n"));
  const most = poll ? MOST_OPTIONS : MOST_ITEMS;
  const items = config.items ?? [];
  const wrong =
    items.length > most
      ? tl("many", { max: most })
      : items.some((i) => i.text.length > ITEM_WORDS)
        ? tl("long", { max: ITEM_WORDS })
        : errors.items;
  return (
    <>
      {poll && (
        <TextInput
          data-autofocus
          label={tp("question")}
          maxLength={300}
          value={config.text ?? ""}
          error={errors.text}
          onChange={(e) => onChange({ ...config, text: e.currentTarget.value })}
        />
      )}
      <Textarea
        data-autofocus={poll ? undefined : true}
        label={poll ? tp("choices") : tc("items")}
        description={poll ? tp("choicesAbout") : tl("about")}
        autosize
        minRows={poll ? 3 : 5}
        maxRows={14}
        value={text}
        error={wrong}
        onChange={(e) => {
          setText(e.currentTarget.value);
          onChange({ ...config, items: linesOf(e.currentTarget.value, was) });
        }}
      />
      {poll && (
        <Switch
          label={tp("many")}
          description={tp("manyAbout")}
          checked={!!config.many}
          onChange={(e) => onChange({ ...config, many: e.currentTarget.checked || undefined })}
        />
      )}
    </>
  );
}

const NEW: TileButton = { name: "", act: "page" };

/** The buttons of a widget: the name of each, what it does, and with what. */
export function ButtonFields({
  page,
  buttons = [NEW],
  error,
  onChange,
}: {
  page: Page;
  buttons?: TileButton[];
  error?: string;
  onChange: (buttons: TileButton[]) => void;
}) {
  const t = useTranslations("pages.buttons");
  const tips = useTranslations("tips.pages");
  const change = (i: number, b: TileButton) => onChange(buttons.map((x, n) => (n === i ? b : x)));
  return (
    <Input.Wrapper label={t("title")} error={error} labelElement="div">
      <ul className="m-0 mt-1.5 flex list-none flex-col gap-3 p-0">
        {buttons.map((b, i) => (
          <li key={i} className="flex flex-col gap-2 rounded-xl border border-line p-2.5">
            <div className="flex items-center gap-2">
              <TextInput
                className="min-w-0 flex-1"
                data-autofocus={i === 0 || undefined}
                aria-label={t("name", { n: i + 1 })}
                placeholder={t("nameHint")}
                maxLength={60}
                value={b.name}
                onChange={(e) => change(i, { ...b, name: e.currentTarget.value })}
              />
              {buttons.length > 1 && (
                <Tooltip label={t("remove", { n: i + 1 })}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    size={36}
                    aria-label={t("remove", { n: i + 1 })}
                    onClick={() => onChange(buttons.filter((_, n) => n !== i))}
                  >
                    <IconTrash size={16} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
              )}
            </div>
            <Select
              aria-label={t("act", { n: i + 1 })}
              allowDeselect={false}
              value={b.act}
              data={ACTS.map((a) => ({
                value: a,
                label: t(`acts.${a}.name`),
                hint: t(`acts.${a}.about`),
                icon: createElement(ACT_ICONS[a], { size: 16, "aria-hidden": true }),
              }))}
              onChange={(a) => a && change(i, { name: b.name, act: a as Act })}
            />
            <Target page={page} button={b} n={i + 1} onChange={(now) => change(i, now)} />
          </li>
        ))}
      </ul>
      {buttons.length < MOST_BUTTONS && (
        <Explained info={tips("buttonNew")}>
          <Button
            className="mt-2"
            size="compact-sm"
            variant="subtle"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => onChange([...buttons, NEW])}
          >
            {t("add")}
          </Button>
        </Explained>
      )}
    </Input.Wrapper>
  );
}

function Target({
  page,
  button: b,
  n,
  onChange,
}: {
  page: Page;
  button: TileButton;
  n: number;
  onChange: (button: TileButton) => void;
}) {
  const t = useTranslations("pages.buttons");
  const pages = usePages(b.act === "page").data ?? [];
  const automations = useAutomations(b.act === "automation").data ?? [];
  switch (b.act) {
    case "page":
      return (
        <Select
          aria-label={t("page")}
          placeholder={t("choose")}
          nothingFoundMessage={t("noPage")}
          allowDeselect={false}
          value={b.page_id ?? null}
          data={pages.filter((p) => p.id !== page.id).map((p) => ({ value: p.id, label: p.name }))}
          onChange={(id) => id && onChange({ ...b, page_id: id })}
        />
      );
    case "automation":
      return (
        <Select
          aria-label={t("automation")}
          placeholder={t("choose")}
          nothingFoundMessage={t("noAutomation")}
          allowDeselect={false}
          value={b.automation_id ?? null}
          data={automations.map((a) => ({ value: a.id, label: a.name }))}
          onChange={(id) => id && onChange({ ...b, automation_id: id })}
        />
      );
    case "ask":
      return (
        <Textarea
          aria-label={t("question")}
          placeholder={t("question")}
          description={t("does.ask")}
          inputWrapperOrder={["label", "input", "description", "error"]}
          autosize
          minRows={2}
          maxRows={8}
          maxLength={2000}
          value={b.text ?? ""}
          onChange={(e) => onChange({ ...b, text: e.currentTarget.value })}
        />
      );
    case "value":
      return <DataTarget button={b} n={n} onChange={onChange} />;
  }
}

/** Which data a button changes, and how: more or less of a number, another value, or yes to no. */
function DataTarget({
  button: b,
  n,
  onChange,
}: {
  button: TileButton;
  n: number;
  onChange: (button: TileButton) => void;
}) {
  const t = useTranslations("pages.buttons");
  const { values } = usePageData();
  const typed = values.filter((v) => !v.source && v.kind !== "places");
  const options = useOptions().filter((o) => typed.some((v) => v.name === o.value));
  const v = typed.find((x) => x.name === b.value);
  const pick = (name: string) => {
    const kind = typed.find((x) => x.name === name)?.kind;
    const { add: _a, set: _s, ...rest } = b;
    onChange({ ...rest, value: name, ...(kind === "number" && { add: 1 }) });
  };
  const put = (worth: unknown) => {
    const { add: _a, ...rest } = b;
    onChange({ ...rest, set: worth });
  };
  return (
    <>
      <Select
        aria-label={t("data")}
        placeholder={t("choose")}
        nothingFoundMessage={t("noData")}
        allowDeselect={false}
        value={b.value ?? null}
        data={options}
        onChange={(name) => name && pick(name)}
      />
      {v?.kind === "number" && (
        <SegmentedControl
          className="self-start"
          size="xs"
          aria-label={t("how", { n })}
          value={b.add === undefined ? "put" : "plus"}
          data={[
            { value: "plus", label: t("plus") },
            { value: "put", label: t("put") },
          ]}
          onChange={(how) => (how === "plus" ? pick(v.name) : put(typeof v.value === "number" ? v.value : 0))}
        />
      )}
      {v?.kind === "number" && b.add !== undefined && (
        <NumberInput
          label={t("amount")}
          description={t("amountAbout")}
          suffix={v.shape.unit ? ` ${v.shape.unit}` : undefined}
          value={b.add}
          onChange={(by) => typeof by === "number" && by !== 0 && onChange({ ...b, add: by })}
        />
      )}
      {v?.kind === "switch" && <p className="m-0 text-xs text-muted">{t("turn")}</p>}
      {v && v.kind !== "switch" && b.add === undefined && (
        <ValueInput value={{ ...v, value: b.set }} label={t("worth")} onChange={put} />
      )}
    </>
  );
}

/** The folder whose pictures an album shows. */
export function AlbumField({
  id,
  error,
  onChange,
}: {
  id?: string;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.album");
  const go = useUi((s) => s.go);
  const folders = useFolders().data ?? [];
  const names = new Map(folders.map((f) => [f.id, f]));
  const above = (parent?: string | null): string[] => {
    const path: string[] = [];
    for (let at = parent; at && path.length < 20; at = names.get(at)?.parent_id) {
      const folder = names.get(at);
      if (!folder) break;
      path.unshift(folder.name);
    }
    return path;
  };
  return (
    <Select
      data-autofocus
      label={t("folder")}
      description={t("folderAbout")}
      placeholder={t("choose")}
      nothingFoundMessage={t("noFolder")}
      allowDeselect={false}
      value={id ?? null}
      error={error}
      data={folders.map((f) => ({
        value: f.id,
        label: f.name,
        hint: above(f.parent_id).join(" / ") || undefined,
        icon: <IconFolder size={16} aria-hidden="true" />,
      }))}
      actions={[{ label: t("new"), run: () => go({ panel: "files" }) }]}
      onChange={(folder_id) => onChange(folder_id ? { folder_id } : {})}
    />
  );
}
