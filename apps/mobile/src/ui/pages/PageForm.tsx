/** The name, the symbol and the colour of a page; for a new one, what it begins with too. The same as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { startIcon, STARTS, startTiles, type Start } from "@bragnan/client/pages";
import { useSavePage, type Page } from "@/pages";
import { useFailure } from "../failure";
import { Actions, Button, Field, Note, Notice, Screen } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { ColourChoice, Miniature, Symbol, useTone } from "./looks";
import { SYMBOLS } from "./symbols";

export function PageForm({
  page,
  start,
  onClose,
  onSaved,
}: {
  page?: Page;
  start?: Start;
  onClose: () => void;
  onSaved: (page: Page) => void;
}) {
  const t = useTranslations("shared.pages");
  const tc = useTranslations("common");
  const theme = useTheme();
  const failure = useFailure();
  const save = useSavePage(page?.id);
  const [begins, setBegins] = useState<Start>(start ?? "day");
  // The name of what it begins with, until another one is written.
  const [typed, setTyped] = useState<string | null>(page?.name ?? null);
  const name = typed ?? (begins === "blank" ? "" : t(`starts.${begins}.name`));
  // Its symbol too.
  const [picked, setIcon] = useState<string | null | undefined>(page ? page.icon : undefined);
  const icon = picked === undefined ? startIcon(begins) : picked;
  const [colour, setColour] = useState<string | null>(page?.colour ?? null);
  const tone = useTone()(colour);
  return (
    <Screen>
      {!page && (
        <View style={styles.starts} accessibilityRole="radiogroup" accessibilityLabel={t("starts.title")}>
          <Text style={[styles.label, { color: theme.text }]}>{t("starts.title")}</Text>
          {STARTS.map((s) => (
            <Pressable
              key={s}
              accessibilityRole="radio"
              accessibilityState={{ checked: s === begins }}
              accessibilityLabel={`${t(`starts.${s}.name`)}. ${t(`starts.${s}.about`)}`}
              onPress={() => setBegins(s)}
              style={[
                styles.start,
                { borderColor: s === begins ? theme.accent : theme.line, backgroundColor: theme.surface },
              ]}
            >
              <View style={styles.picture}>
                <Miniature tiles={startTiles(s)} colour={colour} />
              </View>
              <View style={styles.said}>
                <Text style={[styles.label, { color: theme.text }]}>{t(`starts.${s}.name`)}</Text>
                <Note>{t(`starts.${s}.about`)}</Note>
              </View>
            </Pressable>
          ))}
        </View>
      )}
      <Field label={t("form.name")} value={name} maxLength={80} onChangeText={setTyped} />
      <View style={styles.starts}>
        <Text style={[styles.label, { color: theme.text }]}>{t("form.icon")}</Text>
        <View accessibilityRole="radiogroup" accessibilityLabel={t("form.icon")} style={styles.symbols}>
          {[null, ...Object.keys(SYMBOLS)].map((s) => (
            <Pressable
              key={s ?? "page"}
              accessibilityRole="radio"
              accessibilityLabel={s ? t(`symbols.${s}`) : t("form.iconUsual")}
              accessibilityState={{ checked: s === icon }}
              onPress={() => setIcon(s)}
              style={[
                styles.symbol,
                { borderColor: s === icon ? tone : theme.line, backgroundColor: theme.surface },
                s === icon && { backgroundColor: mix(tone, theme.surface, 0.14) },
              ]}
            >
              <Symbol name={s} color={s === icon ? tone : theme.muted} size={22} />
            </Pressable>
          ))}
        </View>
      </View>
      <ColourChoice label={t("form.colour")} colour={colour} onChange={setColour} />
      {save.isError && <Notice tone="danger">{failure(save.error)}</Notice>}
      <Actions>
        <Button kind="neutral" label={tc("cancel")} onPress={onClose} />
        <Button
          label={page ? tc("save") : t("form.make")}
          disabled={!name.trim()}
          busy={save.isPending}
          onPress={() =>
            save.mutate(
              {
                name: name.trim(),
                icon: icon ?? "",
                colour: colour ?? "",
                ...(!page && { start: begins }),
              },
              { onSuccess: onSaved },
            )
          }
        />
      </Actions>
    </Screen>
  );
}

const styles = StyleSheet.create({
  starts: { gap: 8 },
  label: { fontSize: 14, lineHeight: 20, fontWeight: "500" },
  start: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    borderWidth: 1,
    borderRadius: 14,
    padding: 8,
  },
  picture: { width: 112 },
  said: { flex: 1, gap: 2 },
  symbols: { flexDirection: "row", flexWrap: "wrap", gap: 6 },
  symbol: {
    width: 44,
    height: 44,
    borderRadius: 12,
    borderWidth: 1,
    alignItems: "center",
    justifyContent: "center",
  },
});
