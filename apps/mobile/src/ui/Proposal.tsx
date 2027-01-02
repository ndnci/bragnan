/**
 * A setting the assistant proposes to change (ADR-0140): under the answer that says so, and in the inbox of
 * those who may decide. What needs a key opens on the site, where its form is filled in.
 */
import { useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { passwordDue, saysNoPassword } from "@bragnan/client";
import { ApiError, unwrap, type components } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Actions, Button, Card, Field, Heading, Note, Notice } from "./kit";
import { Text } from "./Text";
import { useTheme } from "./theme";

type Proposed = components["schemas"]["Proposal"];

export function Proposal({
  id,
  ask,
  asking,
}: {
  id: string;
  /** Sends the next message of this conversation. */
  ask: (text: string) => void;
  asking: boolean;
}) {
  const t = useTranslations("shared.proposals");
  const api = useApi();
  const { data: p } = useQuery({
    queryKey: ["inbox", "proposals", id],
    queryFn: () => unwrap(api.GET("/api/v1/proposals/{id}", { params: { path: { id } } })),
  });
  // Others were proposed since: their card says it.
  if (!p || p.status === "replaced") return null;
  if (p.step !== "answered") return <ProposalCard proposal={p} />;
  if (p.status !== "accepted") return <Note>{t("declined", { name: p.name })}</Note>;
  return (
    <Card>
      <Note tone="ok">
        {t(p.kind === "part" ? "installing" : p.kind === "show" ? "shown" : "accepted", { name: p.name })}
      </Note>
      {p.kind !== "show" && (
        <Actions>
          <Button small label={t("goOn")} busy={asking} onPress={() => ask(t("goOnMessage"))} />
        </Actions>
      )}
    </Card>
  );
}

export function ProposalCard({ proposal: p }: { proposal: Proposed }) {
  const t = useTranslations("shared.proposals");
  const tc = useTranslations("common");
  const theme = useTheme();
  const api = useApi();
  const qc = useQueryClient();
  const { session } = useApp();
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState<"accept" | "decline" | "ask" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { step } = p;
  const signInAgain = p.needs_password && !p.has_password;
  const asks = p.needs_password && p.has_password;
  const does = step === "apply" || step === "password";
  const known = step !== "ask" && step !== "wait";
  const send = async (what: "accept" | "decline" | "ask") => {
    setBusy(what);
    setError(null);
    try {
      const path = { params: { path: { id: p.id } } };
      const now = await unwrap(
        what === "accept"
          ? api.POST("/api/v1/proposals/{id}/accept", {
              ...path,
              body: { password: asks ? password : null },
            })
          : what === "decline"
            ? api.POST("/api/v1/proposals/{id}/decline", path)
            : api.POST("/api/v1/proposals/{id}/ask", path),
      );
      setPassword("");
      qc.setQueryData(["inbox", "proposals", p.id], now);
      // What it changed may be on any screen.
      void qc.invalidateQueries();
    } catch (e) {
      const wrong = e instanceof ApiError && e.fields.some((f) => f.field === "password");
      // The sign-in was recent when the card was read: its field comes with what is read now.
      if (passwordDue(e)) await qc.invalidateQueries({ predicate: (q) => saysNoPassword(q.state.data) });
      else
        setError(wrong ? tc("wrongPassword") : e instanceof ApiError && e.message ? e.message : tc("error"));
    } finally {
      setBusy(null);
    }
  };
  const value = (v: string | null | undefined, toggle: boolean) =>
    v == null ? t("empty") : toggle ? t(v === "true" ? "on" : "off") : v;
  const info =
    step === "ask"
      ? t("askInfo")
      : step === "wait"
        ? t("waiting")
        : step === "managed"
          ? t("managed")
          : step === "done"
            ? t("already")
            : step === "screen"
              ? t("fillInInfo")
              : step === "command"
                ? t("command")
                : signInAgain
                  ? t("signInAgain")
                  : p.kind === "show"
                    ? t("showInfo")
                    : null;
  const site = session?.instance.url.replace(/\/$/, "");
  // The form opens on the site from the answer or the inbox, where the same card is.
  const address =
    step === "screen" ? (p.mine && p.run_id ? `/requests/${p.run_id}` : "/inbox") : (p.path ?? "/");
  return (
    <Card>
      {!p.mine && <Note>{t("askedBy", { name: p.user_name })}</Note>}
      <Heading icon="settings">{p.name}</Heading>
      <Note>
        {t(
          p.kind === "personal" || p.kind === "show" ? "onlyYou" : p.kind === "part" ? "install" : "everyone",
        )}
      </Note>
      {p.about ? <Note>{p.about}</Note> : null}
      {p.note ? <Text style={[styles.reason, { color: theme.text }]}>{p.note}</Text> : null}
      {p.changes.length > 0 && (
        <View style={[styles.changes, { borderColor: theme.line, backgroundColor: theme.bg }]}>
          {p.changes.map((c) => {
            const [before, after] = [value(c.before, c.toggle), value(c.after, c.toggle)];
            return (
              <Text
                key={c.name ?? ""}
                accessibilityLabel={
                  known ? `${c.name ? `${c.name}: ` : ""}${t("change", { before, after })}` : undefined
                }
                style={[styles.reason, { color: theme.text }]}
              >
                {c.name ? `${c.name}: ` : ""}
                {known ? `${before} → ` : ""}
                <Text style={styles.strong}>{after}</Text>
              </Text>
            );
          })}
        </View>
      )}
      {p.outside && step !== "wait" ? <Note>{t("outside")}</Note> : null}
      {info ? <Note>{info}</Note> : null}
      {step === "command" && p.command ? (
        <Text selectable style={[styles.command, { color: theme.text }]}>
          {p.command}
        </Text>
      ) : null}
      {asks && does && (
        <Field
          label={t("password")}
          value={password}
          onChangeText={setPassword}
          secureTextEntry
          autoCapitalize="none"
          autoCorrect={false}
          textContentType="password"
        />
      )}
      {error && <Notice tone="danger">{error}</Notice>}
      <Actions>
        {((does && !signInAgain) || (step === "done" && !p.mine)) && (
          <Button
            small
            label={t(
              step === "done"
                ? "tell"
                : p.kind === "part"
                  ? "acceptInstall"
                  : p.kind === "show"
                    ? "show"
                    : "accept",
            )}
            busy={busy === "accept"}
            disabled={!!busy || (asks && does && !password)}
            onPress={() => void send("accept")}
          />
        )}
        {(step === "screen" || step === "open" || step === "command") && site && (
          <Button
            small
            kind="light"
            label={t(step === "screen" ? "fillIn" : "open")}
            onPress={() => void Linking.openURL(`${site}${address}`).catch(() => undefined)}
          />
        )}
        {step === "ask" && (
          <Button
            small
            label={t("ask")}
            busy={busy === "ask"}
            disabled={!!busy}
            onPress={() => void send("ask")}
          />
        )}
        {step !== "wait" && (
          <Button
            small
            kind="neutral"
            label={t(p.mine ? "decline" : "refuse")}
            busy={busy === "decline"}
            disabled={!!busy}
            onPress={() => void send("decline")}
          />
        )}
      </Actions>
    </Card>
  );
}

const styles = StyleSheet.create({
  reason: { fontSize: 15, lineHeight: 21 },
  changes: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, padding: 10, gap: 4 },
  strong: { fontWeight: "600" },
  command: { fontFamily: "monospace", fontSize: 13 },
});
