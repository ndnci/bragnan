/**
 * Actions waiting for the person, those asked at the same time together: allow them, allow everything
 * of the same kind for longer (not for critical ones), or refuse (ADR-0117).
 */
import { useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { whatIsAsked, longerAbout, whyAsked, type Shown, type AskedService } from "@bragnan/client/asked";
import type { ServerAsks } from "@bragnan/client/question";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { useTheme } from "./theme";
import { MONO } from "./fonts";
import { Button, Card, Label, Note, Notice } from "./kit";
import { PhoneQuestion } from "./PhoneQuestion";
import { ServerQuestion } from "./ServerQuestion";
import { useToolName } from "./toolName";
import { Text } from "@/ui/Text";

export interface ApprovalLike {
  id: string;
  tool?: string | null;
  title: string;
  summary: string;
  /** What to show, one thing after the other; empty when `summary` says everything. */
  shown: Shown[];
  risk: string;
  canRemember: boolean;
  /** The connected service it goes to: everything of it can be allowed for longer. */
  service: AskedService | null;
  /** What a connected service asks, instead of an approval. */
  question: ServerAsks | null;
  /** `outside_content` or `unknown_address`: what the request read could be steering it. */
  reason: string | null;
  /** What it would send, what does not fit, or what a check says (`secret`, `second_opinion`, `own_check`). */
  reasonDetail: string | null;
  status: string;
}

/** What an action does: each thing under its name, what is code as code; or its sentence. */
function What({ asked: a }: { asked: ApprovalLike }) {
  const t = useTranslations("shared.approval.fields");
  const ts = useTranslations("shared.approval");
  const theme = useTheme();
  if (a.shown.length === 0) {
    const what = whatIsAsked(a.title, a.summary);
    return what ? <Note>{what}</Note> : null;
  }
  return (
    <View style={styles.what}>
      {a.shown.map((s, i) => {
        const name = t.has(s.name) ? t(s.name) : s.name.replaceAll("_", " ");
        if (s.name === "note") return <Note key={i}>{s.text}</Note>;
        if (!s.code)
          return (
            <Note key={i}>
              {a.shown.length > 1 && `${ts("named", { name })} `}
              <Text selectable style={{ color: theme.text }}>
                {s.text}
              </Text>
            </Note>
          );
        return (
          <View key={i} style={styles.what}>
            <Note>{name}</Note>
            <ScrollView
              nestedScrollEnabled
              style={[styles.code, { borderColor: theme.line, backgroundColor: theme.bg }]}
            >
              <Text selectable style={[styles.mono, { color: theme.text }]}>
                {s.text}
              </Text>
            </ScrollView>
          </View>
        );
      })}
    </View>
  );
}

const LONGER = ["request", "hour", "always"] as const;

type Asked = {
  asked: readonly [ApprovalLike, ...ApprovalLike[]];
  /** Leads to the field, where what is written answers instead of the buttons. */
  onWords?: () => void;
};

/** What waits for the person: an action to allow, a question of a connected service, or one for this phone. */
export function ApprovalCard({ asked, onWords }: Asked) {
  const ts = useTranslations("shared.approval");
  const [a] = asked;
  const card = a.question?.phone ? (
    <PhoneQuestion id={a.id} asks={a.question.phone} status={a.status} />
  ) : a.question ? (
    <ServerQuestion id={a.id} asks={a.question} status={a.status} />
  ) : (
    <ActionCard asked={asked} />
  );
  if (!onWords || a.status !== "pending") return card;
  return (
    <>
      {card}
      <View style={styles.words}>
        <Button kind="plain" label={ts("inWords")} onPress={onWords} />
        <Note>{ts("inWordsAbout")}</Note>
      </View>
    </>
  );
}

function ActionCard({ asked }: Asked) {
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
          <ActionCard key={one.id} asked={[one]} />
        ))}
      </>
    );
  const several = asked.length > 1;
  const why = whyAsked(a.reason, a.reasonDetail);
  const about = longerAbout(a.reason);
  const decide = async (
    approve: boolean,
    remember: "once" | (typeof LONGER)[number],
    /** This action, everything of its connected service (ADR-0225), or everything. */
    covers: "action" | "service" | "everything" = "action",
  ) => {
    setBusy(approve ? (covers === "action" ? remember : `${covers}.${remember}`) : "deny");
    setError(false);
    try {
      const r = await unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id: a.id } },
          body: {
            approve,
            remember,
            all: several,
            service: covers === "service",
            everything: covers === "everything",
          },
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
      {asked.map((one) => (
        <What key={one.id} asked={one} />
      ))}
      {why &&
        (why.care ? (
          <Notice>{ts(why.text, { why: a.reasonDetail ?? "" })}</Notice>
        ) : (
          <Note>{ts(why.text)}</Note>
        ))}
      {a.risk === "critical" && !a.canRemember && !a.shown.some((s) => s.name === "for_minutes") && (
        <Notice tone="warn">{t("critical")}</Notice>
      )}
      {error && <Notice tone="danger">{tc("error")}</Notice>}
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
              <Note>{t(about)}</Note>
              {a.service && about === "sameAction" && (
                <>
                  <Label>{t("everything", { service: a.service.name })}</Label>
                  <View style={styles.row}>
                    {LONGER.filter((remember) => remember !== "always" || a.service?.always).map(
                      (remember) => (
                        <Button
                          key={remember}
                          kind="plain"
                          label={t(remember)}
                          busy={busy === `service.${remember}`}
                          disabled={!!busy}
                          onPress={() => void decide(true, remember, "service")}
                        />
                      ),
                    )}
                  </View>
                  <Note>
                    {t(a.service.always ? "everythingAbout" : "everythingDestroys", {
                      service: a.service.name,
                    })}
                  </Note>
                </>
              )}
              <Label>{t("whatever")}</Label>
              <View style={styles.row}>
                {LONGER.filter((remember) => remember !== "always").map((remember) => (
                  <Button
                    key={remember}
                    kind="plain"
                    label={t(remember)}
                    busy={busy === `everything.${remember}`}
                    disabled={!!busy}
                    onPress={() => void decide(true, remember, "everything")}
                  />
                ))}
              </View>
              <Note>{t("whateverAbout")}</Note>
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

const styles = StyleSheet.create({
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  what: { gap: 4 },
  words: { gap: 4, alignItems: "flex-start" },
  code: { maxHeight: 220, borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, padding: 10 },
  mono: { fontFamily: MONO, fontSize: 12, lineHeight: 17 },
});
