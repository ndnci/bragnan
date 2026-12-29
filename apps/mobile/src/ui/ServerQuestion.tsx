/**
 * A connected service asks the person something in the middle of an action (ADR-0164): who asks, in its own
 * words, the fields it wants, or the page it wants opened. Not answering stops the action.
 */
import { useState, type ReactNode } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import {
  draftOf,
  isComplete,
  problemOf,
  replyOf,
  siteOfPage,
  type QuestionField,
  type ServerAsks,
  type Written,
} from "@bragnan/client/question";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Actions, Button, Card, Field, Heading, Label, Note, Notice, Toggle } from "./kit";
import { Pick, PickDate } from "./Pick";

const KEYBOARD = {
  email: "email-address",
  url: "url",
  number: "decimal-pad",
  integer: "number-pad",
} as const;

function Answer({
  field: f,
  value,
  wrong,
  onChange,
}: {
  field: QuestionField;
  value: Written;
  wrong: boolean;
  onChange: (value: Written) => void;
}) {
  const t = useTranslations("shared.question");
  // What is being typed of a number: "1." is not one yet.
  const [typed, setTyped] = useState(value === null ? "" : String(value));
  const problem = wrong ? problemOf(f, value) : null;
  const label = f.required ? `${f.title} *` : f.title;
  const text = typeof value === "string" ? value : "";
  const [date = "", time = ""] = text.split("T");
  const options = f.choices.map((c) => ({ value: c.value, label: c.title }));
  return (
    <View style={styles.field}>
      {f.kind === "switch" ? (
        <View style={styles.row}>
          <View style={styles.grow}>
            <Label>{f.title}</Label>
          </View>
          <Toggle label={f.title} value={value === true} onChange={onChange} />
        </View>
      ) : f.kind === "choice" ? (
        <Pick
          label={label}
          options={options}
          chosen={text ? [text] : []}
          onChange={([one]) => onChange(one ?? null)}
        />
      ) : f.kind === "choices" ? (
        <Pick
          many
          label={label}
          options={options}
          chosen={Array.isArray(value) ? value : []}
          onChange={onChange}
        />
      ) : f.kind === "date" ? (
        <PickDate label={label} value={text} onChange={onChange} />
      ) : f.kind === "date_time" ? (
        <>
          <PickDate label={label} value={date} onChange={(d) => onChange(`${d}T${time || "09:00"}`)} />
          <Field
            label={t("time")}
            value={time}
            placeholder="09:00"
            keyboardType="numbers-and-punctuation"
            onChangeText={(at) => onChange(date && `${date}T${at}`)}
          />
        </>
      ) : f.kind === "number" || f.kind === "integer" ? (
        <Field
          label={label}
          value={typed}
          keyboardType={KEYBOARD[f.kind]}
          onChangeText={(v) => {
            setTyped(v);
            const n = Number(v.replace(",", "."));
            onChange(v.trim() && Number.isFinite(n) ? n : null);
          }}
        />
      ) : (
        <Field
          label={label}
          value={text}
          keyboardType={f.kind === "text" ? undefined : KEYBOARD[f.kind]}
          autoCapitalize={f.kind === "text" ? undefined : "none"}
          onChangeText={onChange}
        />
      )}
      {f.description && <Note>{f.description}</Note>}
      {problem && <Notice tone="danger">{t(`problem.${problem}`)}</Notice>}
    </View>
  );
}

export function ServerQuestion({
  id,
  asks,
  status,
  children,
}: {
  id: string;
  asks: ServerAsks;
  status: string;
  /** Another way to answer, beside its buttons. */
  children?: ReactNode;
}) {
  const t = useTranslations("shared.question");
  const ta = useTranslations("approval");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const [draft, setDraft] = useState(() => draftOf(asks));
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState<"send" | "decline" | null>(null);
  const [answered, setAnswered] = useState<string | null>(null);
  const [error, setError] = useState(false);
  const decide = async (approve: boolean) => {
    if (approve) {
      setTried(true);
      if (!isComplete(asks, draft)) return;
    }
    setBusy(approve ? "send" : "decline");
    setError(false);
    try {
      const r = await unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id } },
          body: { approve, all: false, reply: approve ? (replyOf(asks, draft) as never) : undefined },
        }),
      );
      setAnswered(r.status);
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    } catch {
      setError(true);
    } finally {
      setBusy(null);
    }
  };
  const now = status === "pending" ? (answered ?? status) : status;
  return (
    <Card>
      <Heading icon="ask">{t("title", { server: asks.server })}</Heading>
      {asks.questions.map((q) => (
        <View key={q.key} style={styles.question}>
          <Label>{q.message}</Label>
          {q.url && now === "pending" && (
            <>
              <Note>{q.url}</Note>
              <Button
                small
                kind="light"
                label={t("open", { site: siteOfPage(q.url) })}
                onPress={() => void Linking.openURL(q.url!).catch(() => setError(true))}
              />
              <Note>{t("pageHint")}</Note>
            </>
          )}
          {now === "pending" &&
            q.fields.map((f) => (
              <Answer
                key={f.name}
                field={f}
                value={draft[q.key]?.[f.name] ?? null}
                wrong={tried}
                onChange={(v) => setDraft((d) => ({ ...d, [q.key]: { ...d[q.key], [f.name]: v } }))}
              />
            ))}
        </View>
      ))}
      {error && <Notice tone="danger">{tc("error")}</Notice>}
      {now === "pending" ? (
        <>
          <Note>{t("who", { server: asks.server })}</Note>
          <Actions end start={children}>
            <Button
              small
              kind="neutral"
              label={t("decline")}
              busy={busy === "decline"}
              disabled={!!busy}
              onPress={() => void decide(false)}
            />
            <Button
              small
              label={t(asks.questions.every((q) => q.url) ? "continue" : "send")}
              busy={busy === "send"}
              disabled={!!busy}
              onPress={() => void decide(true)}
            />
          </Actions>
        </>
      ) : (
        <Note tone={now === "approved" ? "ok" : undefined}>
          {now === "expired" ? ta("status.expired") : t(now === "approved" ? "answered" : "declined")}
        </Note>
      )}
    </Card>
  );
}

const styles = StyleSheet.create({
  question: { gap: 10 },
  field: { gap: 4 },
  row: { flexDirection: "row", alignItems: "center", gap: 12 },
  grow: { flex: 1 },
});
