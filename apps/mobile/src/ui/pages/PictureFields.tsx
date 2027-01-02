/** The picture behind a page and how it is shown, with the page as it will be (ADR-0266). */
import { Image, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { Place } from "@bragnan/client/grid";
import { FITS, READY, readyPath, VEILS, type PictureChoice } from "@bragnan/client/pagePicture";
import type { Page } from "@/pages";
import { Actions, Button, Notice, Toggle } from "../kit";
import { Pick } from "../Pick";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { behindPath } from "./Behind";
import { ImageField } from "./fields";
import { Miniature } from "./looks";
import { PHOTOS } from "./photos";

export function PictureFields({
  page,
  tiles,
  colour,
  choice,
  onChange,
}: {
  page?: Page;
  tiles: readonly (Place & { kind: string; colour?: string | null })[];
  colour: string | null;
  choice: PictureChoice;
  onChange: (choice: PictureChoice) => void;
}) {
  const t = useTranslations("shared.pages.behind");
  const theme = useTheme();
  const path = choice.file
    ? `files/${choice.file}/content`
    : choice.ready
      ? readyPath(choice.ready)
      : choice.kept && page
        ? behindPath(page)
        : undefined;
  return (
    <View style={styles.fields}>
      <Text style={[styles.label, { color: theme.text }]}>{t("title")}</Text>
      {page?.picture?.gone && !choice.file && <Notice>{t("gone")}</Notice>}
      <Text style={[styles.label, { color: theme.text }]}>{t("ready")}</Text>
      <Text style={[styles.about, { color: theme.muted }]}>{t("readyAbout")}</Text>
      <View style={styles.photos} accessibilityRole="radiogroup">
        {READY.map((id) => {
          const checked = !choice.file && choice.ready === id;
          return (
            <Pressable
              key={id}
              style={styles.photo}
              accessibilityRole="radio"
              accessibilityState={{ checked }}
              accessibilityLabel={t(`photos.${id}`)}
              // Pressed again, the one that is chosen is taken off.
              onPress={() =>
                onChange(
                  checked ? { ...choice, ready: null, kept: false } : { ...choice, file: null, ready: id },
                )
              }
            >
              <Image
                source={PHOTOS[readyPath(id)]}
                style={[styles.small, { borderColor: checked ? theme.accent : "transparent" }]}
              />
              <Text numberOfLines={1} style={[styles.name, { color: checked ? theme.text : theme.muted }]}>
                {t(`photos.${id}`)}
              </Text>
            </Pressable>
          );
        })}
      </View>
      <Text style={[styles.label, { color: theme.text }]}>{t("own")}</Text>
      <ImageField
        behind
        config={choice.file ? { file_id: choice.file } : {}}
        onChange={({ file_id }) => file_id && onChange({ ...choice, file: file_id, ready: null })}
      />
      {path && (
        <>
          <Miniature tiles={tiles} colour={colour} behind={{ path, looks: choice }} />
          <Text style={[styles.label, { color: theme.text }]}>{t("fit")}</Text>
          <Pick
            label={t("fit")}
            options={FITS.map((value) => ({ value, label: t(`fits.${value}`) }))}
            chosen={[choice.fit]}
            onChange={([fit]) => fit && onChange({ ...choice, fit })}
          />
          <Text style={[styles.label, { color: theme.text }]}>{t("veil")}</Text>
          <Pick
            label={t("veil")}
            options={VEILS.map((value) => ({ value, label: t(`veils.${value}`) }))}
            chosen={[choice.veil]}
            onChange={([veil]) => veil && onChange({ ...choice, veil })}
          />
          <View style={styles.row}>
            <Text style={[styles.label, styles.wide, { color: theme.text }]}>{t("blurred")}</Text>
            <Toggle
              label={t("blurred")}
              value={choice.blurred}
              onChange={(blurred) => onChange({ ...choice, blurred })}
            />
          </View>
          <Actions>
            <Button
              small
              kind="neutral"
              label={t("off")}
              onPress={() => onChange({ ...choice, file: null, ready: null, kept: false })}
            />
          </Actions>
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  fields: { gap: 8 },
  label: { fontSize: 14, lineHeight: 20, fontWeight: "500" },
  about: { fontSize: 13, lineHeight: 18 },
  photos: { flexDirection: "row", flexWrap: "wrap", margin: -4 },
  photo: { width: "33.33%", padding: 4, gap: 4 },
  // A picture of the app brings its own height: without "auto", it keeps it and covers its neighbours.
  small: { width: "100%", height: "auto", aspectRatio: 1.6, borderRadius: 10, borderWidth: 2 },
  name: { fontSize: 12, lineHeight: 16 },
  row: { flexDirection: "row", alignItems: "center", gap: 12 },
  wide: { flex: 1 },
});
