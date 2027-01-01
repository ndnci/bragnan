/** The name, the symbol, the colour and the picture of a page; for a new one, what it begins with too. The same as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { startIcon, STARTS, startTiles, type Start } from "@bragnan/client/pages";
import { pictureChange, pictureOf } from "@bragnan/client/pagePicture";
import { useSavePage, useSetPicture, type Page } from "@/pages";
import { useFailure } from "../failure";
import { Actions, Button, Field, Note, Notice, Screen } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { AskForPage } from "./AskForPage";
import { ColourChoice, Miniature, Symbol, useTone } from "./looks";
import { PictureFields } from "./PictureFields";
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
  const [begins, setBegins] = useState<Start>(start ?? "day");
  // The name of what it begins with, until another one is written.
  const [typed, setTyped] = useState<string | null>(page?.name ?? null);
  const name = typed ?? (begins === "blank" ? "" : t(`starts.${begins}.name`));
  // Its symbol too.
  const [picked, setIcon] = useState<string | null | undefined>(page ? page.icon : undefined);
  const icon = picked === undefined ? startIcon(begins) : picked;
  const [colour, setColour] = useState<string | null>(page?.colour ?? null);
  const tone = useTone()(colour);
  const [behind, setBehind] = useState(() => pictureOf(page));
  const put = useSetPicture();
  /** The page once it is made: what is wrong with its picture does not make a second one. */
  const [made, setMade] = useState<Page | null>(null);
  const known = page ?? made ?? undefined;
  const save = useSavePage(known?.id);
  const failed = save.error ?? put.error;
  const keep = async () => {
    try {
      const now = await save.mutateAsync({
        name: name.trim(),
        icon: icon ?? "",
        colour: colour ?? "",
        ...(!known && { start: begins }),
      });
      if (!page) setMade(now);
      const change = pictureChange(now, behind);
      onSaved(change === undefined ? now : await put.mutateAsync({ id: now.id, change }));
    } catch {
      // Said above the buttons.
    }
  };
  return (
    <Screen>
      {!known && <AskForPage />}
      {!known && (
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
      <PictureFields
        page={page}
        tiles={page ? page.tiles : startTiles(begins)}
        colour={colour}
        choice={behind}
        onChange={setBehind}
      />
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      <Actions>
        <Button kind="neutral" label={tc("cancel")} onPress={onClose} />
        <Button
          label={page ? tc("save") : t("form.make")}
          disabled={!name.trim()}
          busy={save.isPending || put.isPending}
          onPress={() => void keep()}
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
