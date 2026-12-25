/** The arrangements of the home screen (ADR-0156): a drawing and a sentence for each, and the one in use marked. */
import { StyleSheet, View } from "react-native";
import { Stack } from "expo-router";
import { useTranslations } from "use-intl";
import { PHONES, SAME } from "@bragnan/client/layouts";
import { useLayout } from "@/layout";
import { choose, useChoices } from "@/phone";
import { useFailure } from "@/ui/failure";
import { Button, Card, Label, Note, Notice, Row, Screen, Toggle } from "@/ui/kit";
import { LayoutPicture, useScreenshots } from "@/ui/LayoutPicture";
import { Segments } from "@/ui/Segments";
import { mix, useTheme } from "@/ui/theme";
import { Icon } from "@/ui/icons";
import { Text } from "@/ui/Text";

export default function Layouts() {
  const t = useTranslations("shared.layout");
  const own = useTranslations("settings.layout");
  const tc = useTranslations("common");
  const theme = useTheme();
  const failure = useFailure();
  const home = useLayout();
  const look = useChoices()?.layoutLook ?? "pictures";
  const { url } = useScreenshots();
  return (
    <Screen>
      <Stack.Screen options={{ title: t("label") }} />
      <Note>{own("about")}</Note>
      {home.failed && <Notice tone="danger">{failure(home.failed, tc("error"))}</Notice>}
      {url && (
        <Segments
          label={t("looks.label")}
          value={look}
          onChange={(layoutLook) => void choose({ layoutLook })}
          options={[
            { value: "pictures", label: t("looks.pictures") },
            { value: "drawings", label: t("looks.drawings") },
          ]}
        />
      )}
      {PHONES.map((layout) => {
        const current = layout.id === home.layout.id;
        return (
          <Card key={layout.id} style={current ? { borderColor: theme.accent, borderWidth: 2 } : undefined}>
            <View style={styles.head}>
              <View style={styles.name}>
                <Label>{t(`names.${layout.id}`)}</Label>
              </View>
              {current && (
                <View style={[styles.badge, { backgroundColor: mix(theme.accent, theme.surface, 0.16) }]}>
                  <Icon name="check" size={14} width={2.4} color={theme.accent} />
                  <Text style={[styles.current, { color: theme.accent }]}>{t("current")}</Text>
                </View>
              )}
            </View>
            <View style={styles.body}>
              <LayoutPicture layout={layout} width={112} name={t(`names.${layout.id}`)} />
              <View style={styles.words}>
                <Note>{t(`hints.${layout.id}`)}</Note>
                {!current && (
                  <Button
                    small
                    label={t("choose")}
                    accessibilityLabel={`${t("choose")}: ${t(`names.${layout.id}`)}`}
                    onPress={() => home.choose(layout.id)}
                  />
                )}
              </View>
            </View>
          </Card>
        );
      })}
      {home.own && (
        <>
          <Note>{t("sameAs", { name: t(`names.${home.followed.id}`) })}</Note>
          <Button kind="plain" label={t("follow")} onPress={() => home.choose(SAME)} />
        </>
      )}
      <Option label={t("sphere")} help={own("sphereHelp")} on={home.sphere} onChange={home.showSphere} />
      <Option label={t("preview")} help={own("previewHelp")} on={home.preview} onChange={home.showPreview} />
    </Screen>
  );
}

function Option({
  label,
  help,
  on,
  onChange,
}: {
  label: string;
  help: string;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  const theme = useTheme();
  return (
    <Row>
      <View style={styles.name}>
        <Text style={{ color: theme.text, fontSize: 16 }}>{label}</Text>
        <Note>{help}</Note>
      </View>
      <Toggle label={label} value={on} onChange={onChange} />
    </Row>
  );
}

const styles = StyleSheet.create({
  head: { flexDirection: "row", alignItems: "center", gap: 10 },
  name: { flex: 1, gap: 2 },
  badge: {
    flexDirection: "row",
    alignItems: "center",
    gap: 4,
    borderRadius: 12,
    paddingHorizontal: 9,
    paddingVertical: 4,
  },
  current: { fontSize: 12.5, fontWeight: "600" },
  body: { flexDirection: "row", gap: 14 },
  words: { flex: 1, gap: 12, alignItems: "flex-start", justifyContent: "center" },
});
