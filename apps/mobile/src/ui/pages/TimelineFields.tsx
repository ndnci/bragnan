/** What a timeline shows, chosen (ADR-0288): the same fields as on the web. */
import { useEffect, useState } from "react";
import { StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { hourIn, MOST_STEPS, STEP_NOTE, STEP_WORDS, WORDED, type TileStep } from "@bragnan/client/timeline";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { Pick, PickDate } from "../Pick";
import { useTheme } from "../theme";
import { TableFields, type Part } from "./fields";
import { useOptions, WhereField } from "./FollowFields";
import { Switched } from "./ValueInput";

const NEW: TileStep = { text: "" };

export function TimelineFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.timeline");
  const shared = useOptions(["date", "places"]);
  const { steps, values, coming, calendar } = config;
  // Something to write in at once, as long as nothing else is chosen.
  const written = steps ?? (values?.length || config.table_id || calendar ? [] : [NEW]);
  return (
    <>
      <Steps
        steps={written}
        onChange={(now) => onChange({ ...config, steps: now.length ? now : undefined })}
      />
      {(shared.length > 0 || !!values?.length) && (
        <View style={styles.field}>
          <Label>{t("shared")}</Label>
          <Pick
            many
            label={t("shared")}
            options={shared}
            chosen={values ?? []}
            onChange={(names) => onChange({ ...config, values: names.length ? names : undefined })}
          />
          <Note>{t("sharedAbout")}</Note>
        </View>
      )}
      <View style={styles.field}>
        <TableFields
          label={t("table")}
          config={config}
          // The columns of another table are others.
          onChange={(table) =>
            onChange({
              steps,
              values,
              coming,
              calendar,
              ...table,
              ...(table.table_id === config.table_id && {
                day_field: config.day_field,
                what_field: config.what_field,
                note_field: config.note_field,
              }),
            })
          }
        />
        <Note>{t("tableAbout")}</Note>
      </View>
      {config.table_id && <Columns config={config} onChange={onChange} />}
      <View style={styles.field}>
        <Switched
          label={t("calendar")}
          on={!!calendar}
          onChange={(on) => onChange({ ...config, calendar: on || undefined })}
        />
        <Note>{t("calendarAbout")}</Note>
      </View>
      <View style={styles.field}>
        <Switched
          label={t("coming")}
          on={!!coming}
          onChange={(on) => onChange({ ...config, coming: on || undefined })}
        />
        <Note>{t("comingAbout")}</Note>
      </View>
    </>
  );
}

function Columns({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.timeline");
  const api = useApi();
  const { instance } = useApp();
  const id = config.table_id!;
  const table = useQuery({
    queryKey: ["tables", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id } } })),
  });
  const fields = table.data?.fields ?? [];
  const days = fields.filter((f) => f.kind === "date" || f.kind === "date_time");
  const words = fields.filter((f) => WORDED.includes(f.kind));
  const first = days[0]?.key;
  // Most tables have one: nobody has to choose it.
  useEffect(() => {
    if (first && !config.day_field) onChange({ ...config, day_field: first });
  });
  const list = (of: typeof fields) => of.map((f) => ({ value: f.key, label: f.name }));
  if (!table.data) return null;
  if (days.length === 0) return <Notice>{t("noDay")}</Notice>;
  return (
    <>
      <Pick
        titled
        label={t("day")}
        options={list(days)}
        chosen={config.day_field ? [config.day_field] : []}
        onChange={([day]) => day && onChange({ ...config, day_field: day })}
      />
      <Pick
        titled
        label={t("what")}
        options={[{ value: "", label: t("whatFirst") }, ...list(words)]}
        chosen={[config.what_field ?? ""]}
        onChange={([what]) => onChange({ ...config, what_field: what || undefined })}
      />
      <Pick
        titled
        label={t("note")}
        options={[{ value: "", label: t("noNote") }, ...list(words)]}
        chosen={[config.note_field ?? ""]}
        onChange={([note]) => onChange({ ...config, note_field: note || undefined })}
      />
      <WhereField
        table={id}
        where={config.where ?? []}
        onChange={(where) => onChange({ ...config, where: where.length ? where : undefined })}
      />
    </>
  );
}

function Steps({ steps, onChange }: { steps: TileStep[]; onChange: (steps: TileStep[]) => void }) {
  const t = useTranslations("shared.pages.timeline");
  const theme = useTheme();
  const change = (i: number, by: Partial<TileStep>) =>
    onChange(steps.map((s, n) => (n === i ? { ...s, ...by } : s)));
  const move = (i: number, to: number) => {
    const now = [...steps];
    now.splice(to, 0, ...now.splice(i, 1));
    onChange(now);
  };
  return (
    <View style={styles.field}>
      <Label>{t("steps")}</Label>
      <Note>{t("stepsAbout")}</Note>
      {steps.map((s, i) => (
        <View key={i} style={[styles.one, { borderColor: theme.line }]}>
          <View style={styles.between}>
            <View style={styles.grow}>
              <Field
                label={t("textHint")}
                accessibilityLabel={t("text", { n: i + 1 })}
                maxLength={STEP_WORDS}
                value={s.text}
                onChangeText={(text) => change(i, { text })}
              />
            </View>
            {/* The days put the others in order. */}
            {!s.day && i > 0 && (
              <IconButton icon="up" label={t("up", { n: i + 1 })} onPress={() => move(i, i - 1)} />
            )}
            {!s.day && i < steps.length - 1 && (
              <IconButton icon="down" label={t("down", { n: i + 1 })} onPress={() => move(i, i + 1)} />
            )}
            <IconButton
              icon="trash"
              label={t("remove", { n: i + 1 })}
              onPress={() => onChange(steps.filter((_, n) => n !== i))}
            />
          </View>
          <PickDate
            label={t("when", { n: i + 1 })}
            clearable
            value={s.day ?? ""}
            onChange={(day) => change(i, { day: day || undefined, ...(!day && { time: undefined }) })}
          />
          {s.day && <Hour time={s.time} onChange={(time) => change(i, { time })} />}
          <Field
            label={t("noteHint")}
            accessibilityLabel={t("noteOf", { n: i + 1 })}
            maxLength={STEP_NOTE}
            value={s.note ?? ""}
            onChangeText={(note) => change(i, { note: note || undefined })}
          />
        </View>
      ))}
      {steps.length < MOST_STEPS && (
        <Actions>
          <Button small kind="light" icon="plus" label={t("add")} onPress={() => onChange([...steps, NEW])} />
        </Actions>
      )}
    </View>
  );
}

/** The time of a step, which may have none. What is typed is kept once it is one. */
function Hour({ time, onChange }: { time?: string; onChange: (time: string | undefined) => void }) {
  const t = useTranslations("shared.tables");
  const [typed, setTyped] = useState(time ?? "");
  return (
    <>
      <Field
        label={t("hour")}
        placeholder="09:00"
        maxLength={5}
        keyboardType="numbers-and-punctuation"
        value={typed}
        onChangeText={(text) => {
          setTyped(text);
          onChange(hourIn(text));
        }}
      />
      {typed.trim() !== "" && !hourIn(typed) && <Notice>{t("notHour")}</Notice>}
    </>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  grow: { flex: 1 },
  between: { flexDirection: "row", alignItems: "flex-end", gap: 8 },
  one: { borderWidth: 1, borderRadius: 14, padding: 10, gap: 8 },
});
