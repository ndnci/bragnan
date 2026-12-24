/** Taking away everything an import brought (ADR-0136): asked first, then followed, then its archive is there again. */
import { ActivityIndicator, Alert, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import type { Schemas } from "@bragnan/sdk";
import { Icon } from "../icons";
import { Button, Card, Label, Note, Title } from "../kit";
import { useTheme } from "../theme";

type Item = Schemas["AgentImport"];

export function UndoButton({ item, busy, onUndo }: { item: Item; busy: boolean; onUndo: () => void }) {
  const t = useTranslations("shared.imports");
  const tc = useTranslations("common");
  const ask = () =>
    Alert.alert(t("undo.title", { platform: t(`platforms.${item.platform}`) }), t("undo.message"), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("undo.confirm"), style: "destructive", onPress: onUndo },
    ]);
  return <Button kind="danger" label={t("undo.button")} busy={busy} onPress={ask} />;
}

/** An import being undone, then undone. */
export function Undone({ item, starting, onAgain }: { item: Item; starting: boolean; onAgain: () => void }) {
  const t = useTranslations("shared.imports");
  const router = useRouter();
  const platform = t(`platforms.${item.platform}`);
  if (item.status === "undoing")
    return (
      <>
        <Title>{t("undo.running", { platform })}</Title>
        <Card>
          <Step label={t("undo.steps.backup")} state={item.undo_backup_id ? "done" : "running"} />
          <Step label={t("undo.steps.undo")} state={item.undo_backup_id ? "running" : "waiting"} />
        </Card>
        <Note>{t("undo.closable")}</Note>
      </>
    );
  return (
    <>
      <Title>{t("undo.done", { platform })}</Title>
      <Note>{t("undo.doneHint")}</Note>
      {item.archive_bytes != null && <Button label={t("undo.again")} busy={starting} onPress={onAgain} />}
      <Button kind="plain" label={t("undo.backups")} onPress={() => router.push("/backups")} />
    </>
  );
}

function Step({ label, state }: { label: string; state: "waiting" | "running" | "done" }) {
  const theme = useTheme();
  return (
    <View accessible style={styles.step}>
      <View style={styles.mark}>
        {state === "running" && <ActivityIndicator color={theme.accent} />}
        {state === "done" && <Icon name="check" color={theme.ok} size={18} width={2.5} />}
      </View>
      <View style={styles.fill}>
        <Label>{label}</Label>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  step: { flexDirection: "row", alignItems: "center", gap: 12, minHeight: 40 },
  mark: { width: 28, alignItems: "center" },
  fill: { flex: 1 },
});
