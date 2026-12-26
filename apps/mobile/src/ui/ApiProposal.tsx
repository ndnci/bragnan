/**
 * A web API the assistant proposes to connect, under the answer that says so (ADR-0089): where it is, why,
 * and the person's decision, with the key when it needs one. A key already in the vault is chosen on the
 * site, which shows everything the assistant proposes.
 */
import { useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Card, Field, Label, Note, Notice, Toggle } from "./kit";

export function ApiProposal({ id }: { id: string }) {
  const t = useTranslations("api");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const { session } = useApp();
  const { data } = useQuery({ queryKey: ["apis"], queryFn: () => unwrap(api.GET("/api/v1/apis")) });
  const [secret, setSecret] = useState("");
  const [username, setUsername] = useState("");
  const [changes, setChanges] = useState(false);
  const [busy, setBusy] = useState<"approve" | "decline" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const c = data?.find((x) => x.id === id);
  if (!data) return null;
  const p = c?.proposal;
  if (!c || !p)
    return <Note tone={c ? "ok" : undefined}>{c ? t("added", { name: c.name }) : t("declined")}</Note>;
  const { auth } = p.setup;
  const login = auth.as === "basic" || auth.as === "oauth2" || (auth.as === "query" && !!auth.username);
  // A change that sends the key nowhere new goes on with today's.
  const needsKey = auth.as !== "none" && (p.new_host || !c.key);
  const decide = async (approve: boolean) => {
    setBusy(approve ? "approve" : "decline");
    setError(null);
    try {
      const path = { params: { path: { id } } };
      if (approve)
        await unwrap(
          api.POST("/api/v1/apis/{id}/approve", {
            ...path,
            body: {
              allow_changes: changes,
              ...(needsKey ? { key: { secret, username: login ? username : null } } : {}),
            },
          }),
        );
      else await unwrap(api.POST("/api/v1/apis/{id}/decline", path));
      setSecret("");
      void qc.invalidateQueries({ queryKey: ["apis"] });
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    } catch (e) {
      const code = e instanceof ApiError ? e.fields[0]?.code : undefined;
      setError(code === "unauthorized" ? t("refusedKey") : code ? t("notReached") : tc("error"));
    } finally {
      setBusy(null);
    }
  };
  const site = session?.instance.url.replace(/\/$/, "");
  return (
    <Card>
      <Label>{t("title", { name: c.name })}</Label>
      {p.reason ? <Note>{p.reason}</Note> : null}
      <Note>{t("address", { url: p.setup.base_url })}</Note>
      {needsKey && (
        <>
          {login && (
            <Field
              label={t("username")}
              value={username}
              onChangeText={setUsername}
              autoCapitalize="none"
              autoCorrect={false}
            />
          )}
          <Field
            label={t("key")}
            value={secret}
            onChangeText={setSecret}
            secureTextEntry
            autoCapitalize="none"
            autoCorrect={false}
          />
          <Note>{t("keyKept")}</Note>
        </>
      )}
      <View style={styles.line}>
        <View style={styles.fill}>
          <Note>{t(p.allow_changes ? "changesAsked" : "changes")}</Note>
        </View>
        <Toggle label={t("changes")} value={changes} onChange={setChanges} />
      </View>
      {error && <Notice tone="danger">{error}</Notice>}
      <View style={styles.row}>
        <Button
          label={t("approve")}
          busy={busy === "approve"}
          disabled={!!busy || (needsKey && (!secret.trim() || (login && !username.trim())))}
          onPress={() => void decide(true)}
        />
        <Button
          kind="danger"
          label={t("decline")}
          busy={busy === "decline"}
          disabled={!!busy}
          onPress={() => void decide(false)}
        />
        {site && (
          <Button
            kind="plain"
            label={t("onSite")}
            onPress={() => void Linking.openURL(`${site}/account/apis`).catch(() => undefined)}
          />
        )}
      </View>
    </Card>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  fill: { flex: 1 },
});
