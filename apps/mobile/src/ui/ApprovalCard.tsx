/** An action waiting for the person: allow once, for this site, always (not for critical ones), or deny. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Button, Card, Label, Note } from "./kit";
import { useToolName } from "./toolName";

export interface ApprovalLike {
  id: string;
  tool?: string | null;
  title: string;
  summary: string;
  risk: string;
  canRemember: boolean;
  site?: string | null;
  /** `outside_content` or `unknown_address`: what the request read could be steering it. */
  reason?: string | null;
  status: string;
}

export function ApprovalCard({ a }: { a: ApprovalLike }) {
  const t = useTranslations("approval");
  const tc = useTranslations("common");
  const ts = useTranslations("shared.approval");
  const toolName = useToolName();
  const api = useApi();
  const qc = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [status, setStatus] = useState(a.status);
  const [error, setError] = useState(false);
  const decide = async (approve: boolean, remember: "once" | "site" | "always") => {
    setBusy(approve ? remember : "deny");
    setError(false);
    try {
      const r = await unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id: a.id } },
          body: { approve, remember },
        }),
      );
      setStatus(r.status);
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    } catch {
      setError(true);
    } finally {
      setBusy(null);
    }
  };
  const pending = status === "pending";
  return (
    <Card>
      <Label>{t("title", { title: toolName(a.tool, a.title) })}</Label>
      {a.summary ? <Note>{a.summary}</Note> : null}
      {a.reason && <Note>{ts(a.reason === "unknown_address" ? "unknownAddress" : "outsideContent")}</Note>}
      {a.risk === "critical" && <Note tone="warn">{t("critical")}</Note>}
      {error && <Note tone="danger">{tc("error")}</Note>}
      {pending ? (
        <View style={styles.row}>
          <Button
            label={t("allow")}
            busy={busy === "once"}
            disabled={!!busy}
            onPress={() => void decide(true, "once")}
          />
          {a.site && (
            <Button
              kind="plain"
              label={t("site", { site: a.site })}
              busy={busy === "site"}
              disabled={!!busy}
              onPress={() => void decide(true, "site")}
            />
          )}
          {a.canRemember && a.risk !== "critical" && (
            <Button
              kind="plain"
              label={t("always")}
              busy={busy === "always"}
              disabled={!!busy}
              onPress={() => void decide(true, "always")}
            />
          )}
          <Button
            kind="danger"
            label={t("deny")}
            busy={busy === "deny"}
            disabled={!!busy}
            onPress={() => void decide(false, "once")}
          />
        </View>
      ) : (
        <Note tone={status === "approved" ? "ok" : undefined}>
          {t(`status.${["approved", "denied", "expired"].includes(status) ? status : "pending"}`)}
        </Note>
      )}
    </Card>
  );
}

const styles = StyleSheet.create({ row: { flexDirection: "row", flexWrap: "wrap", gap: 8 } });
