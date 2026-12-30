/** The colours of the interface, to choose one (ADR-0258): the same as in the web app (components/AccentPicker.tsx). */
import { Pressable, StyleSheet, useColorScheme, View } from "react-native";
import { useTranslations } from "use-intl";
import { ACCENTS, accentOn } from "@bragnan/client/accents";
import { useAccentChoice } from "@/accent";
import { useFailure } from "./failure";
import { Icon } from "./icons";
import { Button, Note, Notice } from "./kit";
import { Text } from "./Text";
import { useTheme } from "./theme";

export function AccentPicker() {
  const t = useTranslations("shared.accent");
  const tc = useTranslations("common");
  const theme = useTheme();
  const page = useColorScheme() === "dark" ? "dark" : "light";
  const failure = useFailure();
  const { accent, instance, follows, can, failed, choose, follow } = useAccentChoice();
  if (!can) return null;
  return (
    <View style={styles.all}>
      <Text style={{ color: theme.text, fontSize: 16 }}>{t("label")}</Text>
      <Note>{t("about")}</Note>
      <View accessibilityRole="radiogroup" accessibilityLabel={t("label")} style={styles.colours}>
        {ACCENTS.map((a) => {
          const on = a.id === accent.id;
          const colour = accentOn(a, page);
          return (
            <Pressable
              key={a.id}
              accessibilityRole="radio"
              accessibilityLabel={t(`names.${a.id}`)}
              accessibilityState={{ checked: on }}
              onPress={() => choose(a.id)}
              style={[styles.one, on && { borderColor: colour }]}
            >
              <View style={[styles.swatch, { backgroundColor: colour }]}>
                {on && <Icon name="check" size={16} width={3} color={theme.accentText} />}
              </View>
            </Pressable>
          );
        })}
      </View>
      <View style={styles.said}>
        <Text style={{ color: theme.text, fontSize: 14, fontWeight: "500" }}>{t(`names.${accent.id}`)}</Text>
        {follows ? (
          <Note>{t("ofInstance")}</Note>
        ) : (
          <Button
            small
            kind="plain"
            label={t("follow", { name: t(`names.${instance.id}`) })}
            onPress={follow}
          />
        )}
      </View>
      {failed && <Notice tone="danger">{failure(failed, tc("error"))}</Notice>}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 6 },
  colours: { flexDirection: "row", flexWrap: "wrap", gap: 4, marginTop: 2 },
  // As large as a finger; the ring says which one is chosen.
  one: {
    width: 44,
    height: 44,
    borderRadius: 22,
    borderWidth: 2,
    borderColor: "transparent",
    alignItems: "center",
    justifyContent: "center",
  },
  swatch: { width: 30, height: 30, borderRadius: 15, alignItems: "center", justifyContent: "center" },
  said: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 10, minHeight: 36 },
});
