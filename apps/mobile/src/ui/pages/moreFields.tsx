/** What a map, a checklist, a poll, buttons and an album show, chosen (ADR-0288): the same fields as on the web. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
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
} from "@bragnan/client/pages";
import { unwrap } from "@bragnan/sdk";
import { usePages, type Page } from "@/pages";
import { useApi, useApp } from "@/state";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { Segments } from "../Segments";
import { useTheme } from "../theme";
import { usePageData } from "./data";
import type { Part } from "./fields";
import { useOptions } from "./FollowFields";
import { numberIn, Places, Switched, ValueInput } from "./ValueInput";

/** What a map shows: places of its own, those of the data of the page, the way between them, and where each person is. */
export function MapFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.map");
  const td = useTranslations("shared.pages.data");
  const shared = useOptions(["place", "places"]);
  return (
    <>
      <Places
        label={t("places")}
        add={td("placeAdd")}
        places={config.places ?? []}
        onChange={(places) => onChange({ ...config, places: places.length ? places : undefined })}
      />
      {(shared.length > 0 || !!config.values?.length) && (
        <View style={styles.field}>
          <Label>{t("shared")}</Label>
          <Pick
            many
            label={t("shared")}
            options={shared}
            chosen={config.values ?? []}
            onChange={(values) => onChange({ ...config, values: values.length ? values : undefined })}
          />
          <Note>{t("sharedAbout")}</Note>
        </View>
      )}
      <View style={styles.field}>
        <Label>{t("way")}</Label>
        <Pick
          label={t("way")}
          options={(["none", ...WAYS] as const).map((w) => ({ value: w, label: t(`ways.${w}`) }))}
          chosen={[config.way ?? "none"]}
          onChange={([w]) => onChange({ ...config, way: WAYS.find((x) => x === w) })}
        />
        <Note>{t("wayAbout")}</Note>
      </View>
      <View style={styles.field}>
        <Switched
          label={t("me")}
          on={!!config.me}
          onChange={(me) => onChange({ ...config, me: me || undefined })}
        />
        <Note>{t("meAbout")}</Note>
      </View>
    </>
  );
}

/** The lines of a checklist, or the question of a poll and its choices, one per line. */
export function LinesField({ kind, config, onChange }: Part & { kind: "checklist" | "poll" }) {
  const tc = useTranslations("shared.pages.checklist");
  const tp = useTranslations("shared.pages.poll");
  const tl = useTranslations("shared.pages.lines");
  const poll = kind === "poll";
  // The names of the lines that were there when the form was opened: what is typed is compared with them.
  const [was] = useState(config.items);
  const [text, setText] = useState((config.items ?? []).map((i) => i.text).join("\n"));
  const most = poll ? MOST_OPTIONS : MOST_ITEMS;
  const items = config.items ?? [];
  return (
    <>
      {poll && (
        <Field
          label={tp("question")}
          maxLength={300}
          value={config.text ?? ""}
          onChangeText={(asked) => onChange({ ...config, text: asked })}
        />
      )}
      <Field
        multiline
        textAlignVertical="top"
        label={poll ? tp("choices") : tc("items")}
        value={text}
        onChangeText={(now) => {
          setText(now);
          onChange({ ...config, items: linesOf(now, was) });
        }}
      />
      <Note>{poll ? tp("choicesAbout") : tl("about")}</Note>
      {items.length > most && <Notice>{tl("many", { max: most })}</Notice>}
      {items.some((i) => i.text.length > ITEM_WORDS) && <Notice>{tl("long", { max: ITEM_WORDS })}</Notice>}
      {poll && (
        <View style={styles.field}>
          <Switched
            label={tp("many")}
            on={!!config.many}
            onChange={(many) => onChange({ ...config, many: many || undefined })}
          />
          <Note>{tp("manyAbout")}</Note>
        </View>
      )}
    </>
  );
}

const NEW: TileButton = { name: "", act: "page" };

/** The buttons of a widget: the name of each, what it does, and with what. */
export function ButtonFields({ page, config, onChange }: Part & { page: Page }) {
  const t = useTranslations("shared.pages.buttons");
  const theme = useTheme();
  const buttons = config.buttons ?? [NEW];
  const put = (now: TileButton[]) => onChange({ buttons: now });
  const change = (i: number, b: TileButton) => put(buttons.map((x, n) => (n === i ? b : x)));
  return (
    <View style={styles.field}>
      <Label>{t("title")}</Label>
      {buttons.map((b, i) => (
        <View key={i} style={[styles.one, { borderColor: theme.line }]}>
          <View style={styles.between}>
            <View style={styles.grow}>
              <Field
                label={t("nameHint")}
                accessibilityLabel={t("name", { n: i + 1 })}
                maxLength={60}
                value={b.name}
                onChangeText={(name) => change(i, { ...b, name })}
              />
            </View>
            {buttons.length > 1 && (
              <IconButton
                icon="trash"
                label={t("remove", { n: i + 1 })}
                onPress={() => put(buttons.filter((_, n) => n !== i))}
              />
            )}
          </View>
          <Pick
            titled
            label={t("act", { n: i + 1 })}
            options={ACTS.map((a) => ({
              value: a,
              label: t(`acts.${a}.name`),
              note: t(`acts.${a}.about`),
            }))}
            chosen={[b.act]}
            onChange={([a]) => a && change(i, { name: b.name, act: a as Act })}
          />
          <Target page={page} button={b} n={i + 1} onChange={(now) => change(i, now)} />
        </View>
      ))}
      {buttons.length < MOST_BUTTONS && (
        <Actions>
          <Button small kind="light" icon="plus" label={t("add")} onPress={() => put([...buttons, NEW])} />
        </Actions>
      )}
    </View>
  );
}

interface Aim {
  button: TileButton;
  n: number;
  onChange: (button: TileButton) => void;
}

function Target({ page, button: b, n, onChange }: Aim & { page: Page }) {
  const t = useTranslations("shared.pages.buttons");
  const api = useApi();
  const { instance } = useApp();
  const pages = usePages(b.act === "page").data ?? [];
  const automations =
    useQuery({
      queryKey: ["automations", instance?.id],
      enabled: b.act === "automation",
      queryFn: () => unwrap(api.GET("/api/v1/automations")),
    }).data ?? [];
  switch (b.act) {
    case "page":
      return (
        <Pick
          titled
          label={t("page")}
          options={pages.filter((p) => p.id !== page.id).map((p) => ({ value: p.id, label: p.name }))}
          chosen={b.page_id ? [b.page_id] : []}
          onChange={([id]) => id && onChange({ ...b, page_id: id })}
        />
      );
    case "automation":
      return (
        <Pick
          titled
          label={t("automation")}
          options={automations.map((a) => ({ value: a.id, label: a.name }))}
          chosen={b.automation_id ? [b.automation_id] : []}
          onChange={([id]) => id && onChange({ ...b, automation_id: id })}
        />
      );
    case "ask":
      return (
        <>
          <Field
            multiline
            label={t("question")}
            maxLength={2000}
            value={b.text ?? ""}
            onChangeText={(text) => onChange({ ...b, text })}
          />
          <Note>{t("does.ask")}</Note>
        </>
      );
    case "value":
      return <DataTarget button={b} n={n} onChange={onChange} />;
  }
}

/** Which data a button changes, and how: more or less of a number, another value, or yes to no. */
function DataTarget({ button: b, n, onChange }: Aim) {
  const t = useTranslations("shared.pages.buttons");
  const { values } = usePageData();
  const typed = values.filter((v) => !v.source && v.kind !== "places");
  const options = useOptions().filter((o) => typed.some((v) => v.name === o.value));
  const v = typed.find((x) => x.name === b.value);
  const [amount, setAmount] = useState(String(b.add ?? 1));
  const pick = (name: string) => {
    const kind = typed.find((x) => x.name === name)?.kind;
    const { add: _a, set: _s, ...rest } = b;
    setAmount("1");
    onChange({ ...rest, value: name, ...(kind === "number" && { add: 1 }) });
  };
  const put = (worth: unknown) => {
    const { add: _a, ...rest } = b;
    onChange({ ...rest, set: worth });
  };
  return (
    <>
      <Pick
        titled
        label={t("data")}
        options={options}
        chosen={b.value ? [b.value] : []}
        onChange={([name]) => name && pick(name)}
      />
      {options.length === 0 && <Note>{t("noData")}</Note>}
      {v?.kind === "number" && (
        <Segments
          label={t("how", { n })}
          value={b.add === undefined ? "put" : "plus"}
          options={[
            { value: "plus", label: t("plus") },
            { value: "put", label: t("put") },
          ]}
          onChange={(how) => (how === "plus" ? pick(v.name) : put(typeof v.value === "number" ? v.value : 0))}
        />
      )}
      {v?.kind === "number" && b.add !== undefined && (
        <>
          <Field
            label={v.shape.unit ? `${t("amount")} (${v.shape.unit})` : t("amount")}
            keyboardType="numbers-and-punctuation"
            value={amount}
            onChangeText={(now) => {
              setAmount(now);
              const by = numberIn(now);
              if (by) onChange({ ...b, add: by });
            }}
          />
          <Note>{t("amountAbout")}</Note>
        </>
      )}
      {v?.kind === "switch" && <Note>{t("turn")}</Note>}
      {v && v.kind !== "switch" && b.add === undefined && (
        <ValueInput value={{ ...v, value: b.set }} label={t("worth")} onChange={put} />
      )}
    </>
  );
}

/** The folder whose pictures an album shows. */
export function AlbumField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.album");
  const api = useApi();
  const { instance } = useApp();
  const folders =
    useQuery({
      queryKey: ["folders", instance?.id],
      queryFn: () => unwrap(api.GET("/api/v1/folders")),
    }).data ?? [];
  const parent = (id?: string | null) => folders.find((f) => f.id === id)?.name;
  return (
    <View style={styles.field}>
      <Label>{t("folder")}</Label>
      <Pick
        label={t("folder")}
        options={folders.map((f) => ({ value: f.id, label: f.name, note: parent(f.parent_id) }))}
        chosen={config.folder_id ? [config.folder_id] : []}
        onChange={([folder_id]) => onChange(folder_id ? { folder_id } : {})}
      />
      <Note>{t("folderAbout")}</Note>
    </View>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  grow: { flex: 1 },
  between: { flexDirection: "row", alignItems: "flex-end", gap: 8 },
  one: { borderWidth: 1, borderRadius: 14, padding: 10, gap: 8 },
});
