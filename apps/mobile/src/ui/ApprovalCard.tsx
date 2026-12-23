/**
 * Actions waiting for the person, those asked at the same time together: allow them, allow everything
 * of the same kind for longer (not for critical ones), or refuse (ADR-0117).
 */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { whatIsAsked } from "@bragnan/client/asked";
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
  /** `outside_content` or `unknown_address`: what the request read could be steering it. */
  reason: string | null;
  status: string;
}

const LONGER = ["request", "hour", "always"] as const;

export function ApprovalCard({ asked }: { asked: readonly [ApprovalLike, ...ApprovalLike[]] }) {
  const t = useTranslations("approval");
  const tc = useTranslations("common");
  const ts = useTranslations("shared.approval");
  const toolName = useToolName();
  const api = useApi();
  const qc = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState(false);
  const [oneByOne, setOneByOne] = useState(false);
  const [a] = asked;
  if (oneByOne)
    return (
      <>
        {asked.map((one) => (
          <ApprovalCard key={one.id} asked={[one]} />
        ))}
      </>
    );
  const several = asked.length > 1;
  const decide = async (approve: boolean, remember: "once" | (typeof LONGER)[number]) => {
    setBusy(approve ? remember : "deny");
    setError(false);
    try {
      const r = await unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id: a.id } },
          body: { approve, remember, all: several },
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
  const now = a.status === "pending" ? (status ?? a.status) : a.status;
  return (
    <Card>
      <Label>
        {several
          ? t("titleSeveral", { title: toolName(a.tool, a.title), count: asked.length })
          : t("title", { title: toolName(a.tool, a.title) })}
      </Label>
      {asked.map((one) => {
        const what = whatIsAsked(one.title, one.summary);
        return what ? <Note key={one.id}>{what}</Note> : null;
      })}
      {a.reason && <Note>{ts(a.reason === "unknown_address" ? "unknownAddress" : "outsideContent")}</Note>}
      {a.risk === "critical" && <Note tone="warn">{t("critical")}</Note>}
      {error && <Note tone="danger">{tc("error")}</Note>}
      {now === "pending" ? (
        <>
          <View style={styles.row}>
            <Button
              label={t(several ? "allowAll" : "allow")}
              busy={busy === "once"}
              disabled={!!busy}
              onPress={() => void decide(true, "once")}
            />
            <Button
              kind="danger"
              label={t(several ? "denyAll" : "deny")}
              busy={busy === "deny"}
              disabled={!!busy}
              onPress={() => void decide(false, "once")}
            />
            {several && (
              <Button
                kind="plain"
                label={t("oneByOne")}
                disabled={!!busy}
                onPress={() => setOneByOne(true)}
              />
            )}
          </View>
          {a.canRemember && (
            <>
              <View style={styles.row}>
                {LONGER.map((remember) => (
                  <Button
                    key={remember}
                    kind="plain"
                    label={t(remember)}
                    busy={busy === remember}
                    disabled={!!busy}
                    onPress={() => void decide(true, remember)}
                  />
                ))}
              </View>
              <Note>{t(a.reason === "unknown_address" ? "anyAddress" : "sameAction")}</Note>
            </>
          )}
        </>
      ) : (
        <Note tone={now === "approved" ? "ok" : undefined}>
          {t(`status.${["approved", "denied", "expired"].includes(now) ? now : "pending"}`)}
        </Note>
      )}
    </Card>
  );
}

const styles = StyleSheet.create({ row: { flexDirection: "row", flexWrap: "wrap", gap: 8 } });
