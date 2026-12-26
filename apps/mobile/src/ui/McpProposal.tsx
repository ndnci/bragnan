/**
 * An MCP server the assistant proposes to connect, under the answer that says so (ADR-0185): where it is,
 * why, and the person's decision. A server with a sign-in is connected on the site, where the service sends
 * the browser back; one that wants a token takes it here.
 */
import { useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Card, Field, Label, Note, Notice } from "./kit";

export function McpProposal({ id }: { id: string }) {
  const t = useTranslations("mcp");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const { session } = useApp();
  const { data } = useQuery({
    queryKey: ["mcp", "servers"],
    queryFn: () => unwrap(api.GET("/api/v1/mcp/servers")),
  });
  const [token, setToken] = useState("");
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState<"approve" | "decline" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const s = data?.servers.find((x) => x.id === id);
  if (!data) return null;
  if (!s?.proposal)
    return <Note tone={s ? "ok" : undefined}>{s ? t("connected", { name: s.name }) : t("declined")}</Note>;
  const site = session?.instance.url.replace(/\/$/, "");
  const onSite = () => void Linking.openURL(`${site}/account/mcp`).catch(() => undefined);
  const decide = async (approve: boolean) => {
    setBusy(approve ? "approve" : "decline");
    setError(null);
    try {
      const path = { params: { path: { id } } };
      if (approve)
        await unwrap(
          api.POST("/api/v1/mcp/servers/{id}/approve", { ...path, body: { token: token.trim() || null } }),
        );
      else await unwrap(api.DELETE("/api/v1/mcp/servers/{id}", path));
      setToken("");
      void qc.invalidateQueries({ queryKey: ["mcp"] });
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    } catch (e) {
      const code = e instanceof ApiError ? e.fields[0]?.code : undefined;
      if (code === "sign_in_required" && site) {
        setError(t("signIn"));
        onSite();
      } else if (code === "unauthorized" && !asking) setAsking(true);
      else setError(code === "unauthorized" ? t("refusedToken") : code ? t("notReached") : tc("error"));
    } finally {
      setBusy(null);
    }
  };
  return (
    <Card>
      <Label>{t("title", { name: s.name })}</Label>
      <Note>{s.proposal.reason}</Note>
      <Note>{t("address", { url: s.url ?? "" })}</Note>
      {s.proposal.outside && <Notice>{t("outside")}</Notice>}
      {asking && (
        <>
          <Field
            label={t("token")}
            value={token}
            onChangeText={setToken}
            secureTextEntry
            autoCapitalize="none"
            autoCorrect={false}
          />
          <Note>{t("tokenKept")}</Note>
        </>
      )}
      {error && <Notice>{error}</Notice>}
      <View style={styles.row}>
        <Button
          label={t("connect")}
          busy={busy === "approve"}
          disabled={!!busy || (asking && !token.trim())}
          onPress={() => void decide(true)}
        />
        <Button
          kind="danger"
          label={t("decline")}
          busy={busy === "decline"}
          disabled={!!busy}
          onPress={() => void decide(false)}
        />
        {site && <Button kind="plain" label={t("onSite")} onPress={onSite} />}
      </View>
    </Card>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
});
