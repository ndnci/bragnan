/** What Bragnan says of an import before it starts, and how far it is with the rest of the work after (ADR-0233). */
import { ActivityIndicator, StyleSheet, View } from "react-native";
import { router } from "expo-router";
import { useTranslations } from "use-intl";
import type { Schemas } from "@bragnan/sdk";
import { Button, Card, Label, Note } from "../kit";
import { Markdown } from "../Markdown";
import { useTheme } from "../theme";

export function LookedAt({
  item,
  offered,
  asking,
  onAsk,
}: {
  item: Schemas["AgentImport"];
  /** The instance lets Bragnan take care of it. */
  offered: boolean;
  asking: boolean;
  onAsk: () => void;
}) {
  const t = useTranslations("shared.imports.look");
  const theme = useTheme();
  const stage = item.status === "done" ? "after" : "before";
  // The conversation that looked before is not yet the one that finishes.
  const began = stage === "before" ? !!item.run_id : !!item.asked?.then;
  const said = stage === "before" ? item.summary : null;
  if (!offered && !item.run_id) return null;
  return (
    <Card>
      <Label>{t("title")}</Label>
      {said ? <Markdown source={said} /> : null}
      {item.busy ? (
        <View style={styles.busy} accessibilityLiveRegion="polite">
          <ActivityIndicator size="small" color={theme.accent} />
          <View style={styles.fill}>
            <Note>{t(`${stage}.busy`)}</Note>
          </View>
        </View>
      ) : (
        !said && <Note>{t(began ? `${stage}.over` : `${stage}.offerHint`)}</Note>
      )}
      {offered && !item.busy && !said && !(began && stage === "after") && (
        <Button small label={t(began ? "again" : `${stage}.offer`)} busy={asking} onPress={onAsk} />
      )}
      {item.run_id && (
        <Button
          small
          kind="plain"
          label={t("open")}
          onPress={() => router.push({ pathname: "/chat", params: { request: item.run_id! } })}
        />
      )}
    </Card>
  );
}

/** What it ran without a model: Bragnan writes them again. */
export function Programs({
  programs,
  about,
}: {
  programs: Schemas["AgentImportProgram"][];
  /** What becomes of them. */
  about: string;
}) {
  const t = useTranslations("shared.imports.preview");
  if (programs.length === 0) return null;
  return (
    <Card>
      <Label>{t("programs")}</Label>
      <Note>{about}</Note>
      {programs.map((p, i) => (
        <View key={i} style={styles.fill}>
          <Label>{p.name}</Label>
          <Note>{[p.rhythm, p.command, !p.was_on && t("programOff")].filter(Boolean).join(" · ")}</Note>
        </View>
      ))}
    </Card>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1, gap: 2 },
  busy: { flexDirection: "row", alignItems: "center", gap: 10 },
});
