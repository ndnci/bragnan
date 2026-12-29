/**
 * The assistant asks this phone for one thing (ADR-0171): what it wants and why, then what would be sent, and only then
 * the button that sends it. Not answering lets the request go on without it.
 */
import { useState, type ReactNode } from "react";
import { Linking, ScrollView, StyleSheet, View } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { eventLines, wantOf, whenOf, type PhoneAsks, type Written } from "@bragnan/client/phone";
import { unwrap } from "@bragnan/sdk";
import { give, type Given, type Without } from "@/given";
import { useApi } from "@/state";
import { Actions, Button, Card, Heading, Label, Note, Notice } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

type Say = (d: Date, how: Written) => string;

/** All that would be sent, as it is. */
function Preview({ given, say }: { given: Given; say: Say }) {
  const t = useTranslations("phoneAsks");
  const theme = useTheme();
  const lines =
    given.what === "where"
      ? [
          t("place", { meters: Math.round(given.phone.accuracy ?? 0) }),
          `${given.phone.latitude.toFixed(5)}, ${given.phone.longitude.toFixed(5)}`,
        ]
      : given.what === "contact"
        ? [given.phone.name, ...given.phone.phones, ...given.phone.emails, ...given.phone.addresses]
        : given.what === "events"
          ? given.phone.events.length === 0
            ? [t("noEvents")]
            : given.phone.events.map((e) =>
                [e.title, whenOf(e, say), e.all_day && t("allDay"), e.place].filter(Boolean).join("\n"),
              )
          : [];
  return (
    <>
      <Note>{t("willSend")}</Note>
      {given.what === "events" && given.phone.events.length > 0 && (
        <Label>{t("events", { count: given.phone.events.length })}</Label>
      )}
      <ScrollView
        nestedScrollEnabled
        style={[styles.preview, { borderColor: theme.line, backgroundColor: theme.bg }]}
        contentContainerStyle={styles.lines}
      >
        {lines.map((line, i) => (
          <Text key={i} selectable style={[styles.line, { color: theme.text }]}>
            {line}
          </Text>
        ))}
      </ScrollView>
    </>
  );
}

export function PhoneQuestion({
  id,
  asks,
  status,
  children,
}: {
  id: string;
  asks: PhoneAsks;
  status: string;
  /** Another way to answer, beside its buttons. */
  children?: ReactNode;
}) {
  const t = useTranslations("phoneAsks");
  const tw = useTranslations("shared.phoneWant");
  const ta = useTranslations("approval");
  const tc = useTranslations("common");
  const format = useFormatter();
  const api = useApi();
  const qc = useQueryClient();
  const [given, setGiven] = useState<Given | null>(null);
  const [without, setWithout] = useState<Exclude<Without, "closed"> | "failed" | null>(null);
  const [busy, setBusy] = useState<"get" | "send" | "decline" | null>(null);
  const [answered, setAnswered] = useState<string | null>(null);
  const [error, setError] = useState(false);
  const say: Say = (d, how) => format.dateTime(d, how);
  const [want, names] = wantOf(asks.want, say);

  const decide = async (what: Given | null) => {
    setBusy(what ? "send" : "decline");
    setError(false);
    try {
      const r = await unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id } },
          body: { approve: !!what, all: false, reply: what ? ({ phone: what.phone } as never) : undefined },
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
  const get = async () => {
    setBusy("get");
    setWithout(null);
    const got = await give(asks.want).catch(() => "failed" as const);
    setBusy(null);
    if (got === "closed") return;
    if (typeof got === "string") return setWithout(got);
    setGiven(got);
    // The window of the calendar was the question: all there is to send is that it was answered.
    if (got.what === "add_event") await decide(got);
  };

  const now = status === "pending" ? (answered ?? status) : status;
  return (
    <Card>
      <Heading icon="phoneAsk">{t("title")}</Heading>
      <Label>{tw(want, names)}</Label>
      {eventLines(asks.want, say).map((line) => (
        <Note key={line}>{line}</Note>
      ))}
      <Note>{asks.why}</Note>
      {now === "pending" ? (
        <>
          {given && given.what !== "add_event" && <Preview given={given} say={say} />}
          {without && (
            <Notice tone={without === "failed" ? "danger" : "warn"}>
              {t(without === "denied" ? "notAllowed" : without)}
            </Notice>
          )}
          {error && <Notice tone="danger">{tc("error")}</Notice>}
          <Actions end start={children}>
            <Button
              small
              kind="neutral"
              label={t("decline")}
              busy={busy === "decline"}
              // Looking for a position takes a while: nobody has to wait for it to say no.
              disabled={!!busy && busy !== "get"}
              onPress={() => void decide(null)}
            />
            {without === "denied" && (
              <Button
                small
                kind="light"
                label={t("openSettings")}
                disabled={!!busy}
                onPress={() => void Linking.openSettings()}
              />
            )}
            {given ? (
              <Button
                small
                label={t("send")}
                busy={busy === "send"}
                disabled={!!busy}
                onPress={() => void decide(given)}
              />
            ) : (
              without !== "unavailable" && (
                <Button
                  small
                  label={t(`get.${asks.want.what}`)}
                  busy={busy === "get"}
                  disabled={!!busy}
                  onPress={() => void get()}
                />
              )
            )}
          </Actions>
        </>
      ) : (
        <Note tone={now === "approved" ? "ok" : undefined}>
          {now === "expired" ? ta("status.expired") : t(now === "approved" ? "sent" : "declined")}
        </Note>
      )}
    </Card>
  );
}

const styles = StyleSheet.create({
  preview: { maxHeight: 240, borderWidth: StyleSheet.hairlineWidth, borderRadius: 10 },
  lines: { padding: 10, gap: 8 },
  line: { fontSize: 14, lineHeight: 19 },
});
