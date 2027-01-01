/** A dictation the instance did not write down: it is on this phone, to be tried again or let go. */
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { Voice } from "@/voice";
import { Button, Note, Notice } from "../kit";

export function VoiceKept({ kept }: { kept: NonNullable<Voice["kept"]> }) {
  const t = useTranslations("shared.composer.voice");
  const tc = useTranslations("common");
  return (
    <View style={styles.kept}>
      <Notice>{`${kept.why} ${t("keptDevice")}`}</Notice>
      {!!kept.words && <Note>{kept.words}</Note>}
      <View style={styles.row}>
        <Button small label={tc("retry")} onPress={kept.retry} />
        <Button small kind="plain" label={t(kept.words ? "leaveWords" : "leave")} onPress={kept.leave} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  kept: { gap: 8 },
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
});
