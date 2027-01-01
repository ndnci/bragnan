/** A page asked of Bragnan in one's own words, beside those made by hand, as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { WISHES } from "@bragnan/client/pages";
import { Button, Field, Note } from "../kit";
import { useTheme } from "../theme";
import { Text } from "../Text";

export function AskForPage() {
  const t = useTranslations("shared.pages.wish");
  const theme = useTheme();
  const router = useRouter();
  const [wish, setWish] = useState("");
  return (
    <View style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
      <Field
        label={t("ask")}
        placeholder={t("example")}
        value={wish}
        multiline
        maxLength={2000}
        onChangeText={setWish}
      />
      <Note>{t("about")}</Note>
      <View style={styles.ideas}>
        {WISHES.map((w) => (
          <Pressable
            key={w}
            accessibilityRole="button"
            onPress={() => setWish(t(`ideas.${w}`))}
            style={({ pressed }) => [
              styles.idea,
              { borderColor: theme.line, backgroundColor: theme.bg, opacity: pressed ? 0.7 : 1 },
            ]}
          >
            <Text style={{ color: theme.text, fontSize: 13.5, lineHeight: 18 }}>{t(`ideas.${w}`)}</Text>
          </Pressable>
        ))}
      </View>
      <Button
        kind="light"
        icon="spark"
        label={t("send")}
        disabled={!wish.trim()}
        // Written in the message box: the person reads it, and sends it.
        onPress={() =>
          router.dismissTo({ pathname: "/chat", params: { write: t("request", { wish: wish.trim() }) } })
        }
      />
    </View>
  );
}

const styles = StyleSheet.create({
  card: { borderWidth: 1, borderRadius: 18, padding: 14, gap: 10 },
  ideas: { gap: 6, alignItems: "flex-start" },
  idea: {
    minHeight: 36,
    justifyContent: "center",
    borderWidth: 1,
    borderRadius: 18,
    paddingHorizontal: 12,
    paddingVertical: 7,
  },
});
