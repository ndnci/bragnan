/** A page asked of Bragnan in one's own words, beside those made by hand, as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { CHANGES, WISHES } from "@bragnan/client/pages";
import type { Page } from "@/pages";
import { Actions, Button, Field, Note, Screen } from "../kit";
import { useTheme } from "../theme";
import { Text } from "../Text";

export function AskForPage() {
  const t = useTranslations("shared.pages.wish");
  return (
    <AskToMake
      label={t("ask")}
      about={t("about")}
      example={t("example")}
      ideas={WISHES.map((w) => t(`ideas.${w}`))}
      request={(wish) => t("request", { wish })}
    />
  );
}

/** A change to a page that is there, asked the same way. */
export function AskToChange({ page, onClose }: { page: Page; onClose: () => void }) {
  const t = useTranslations("shared.pages.rework");
  const tc = useTranslations("common");
  return (
    <Screen>
      <AskToMake
        label={t("ask")}
        about={t("about")}
        example={t("example")}
        ideas={CHANGES.map((c) => t(`ideas.${c}`))}
        request={(wish) => t("request", { name: page.name, wish })}
      />
      <Actions>
        <Button kind="neutral" label={tc("cancel")} onPress={onClose} />
      </Actions>
    </Screen>
  );
}

function AskToMake({
  label,
  about,
  example,
  ideas,
  request,
}: {
  label: string;
  about: string;
  example: string;
  ideas: readonly string[];
  /** The whole request for these words. */
  request: (wish: string) => string;
}) {
  const send = useTranslations("shared.pages.wish")("send");
  const theme = useTheme();
  const router = useRouter();
  const [wish, setWish] = useState("");
  return (
    <View style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
      <Field
        label={label}
        placeholder={example}
        value={wish}
        multiline
        maxLength={2000}
        onChangeText={setWish}
      />
      <Note>{about}</Note>
      <View style={styles.ideas}>
        {ideas.map((idea) => (
          <Pressable
            key={idea}
            accessibilityRole="button"
            onPress={() => setWish(idea)}
            style={({ pressed }) => [
              styles.idea,
              { borderColor: theme.line, backgroundColor: theme.bg, opacity: pressed ? 0.7 : 1 },
            ]}
          >
            <Text style={{ color: theme.text, fontSize: 13.5, lineHeight: 18 }}>{idea}</Text>
          </Pressable>
        ))}
      </View>
      <Button
        kind="light"
        icon="spark"
        label={send}
        disabled={!wish.trim()}
        // Written in the message box: the person reads it, and sends it.
        onPress={() => router.dismissTo({ pathname: "/chat", params: { write: request(wish.trim()) } })}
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
