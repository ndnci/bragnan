/** The arrangements of the home screen (ADR-0156): a drawing and a sentence for each, and the one in use marked. */
import { Alert, StyleSheet, View } from "react-native";
import { Stack, useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { layoutFrom, madeOf, onPhone, ownChoice, PHONES, SAME, type Layout } from "@bragnan/client/layouts";
import { useLayout, useOwnLayouts } from "@/layout";
import { choose, useChoices } from "@/phone";
import { useFailure } from "@/ui/failure";
import { Actions, Button, Card, Label, Note, Notice, Row, Screen, Toggle } from "@/ui/kit";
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
  const router = useRouter();
  const { forget } = useOwnLayouts();
  const nameOf = (l: Layout) => l.name ?? t(l.made ? "make.ofAdministrators" : `names.${l.id}`);
  const failed = home.failed ?? forget.error;
  const askForget = (id: string, name: string) =>
    Alert.alert(t("sure.title", { name }), t("sure.what"), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("sure.do"), style: "destructive", onPress: () => forget.mutate(id) },
    ]);
  return (
    <Screen>
      <Stack.Screen options={{ title: t("label") }} />
      <Note>{own("about")}</Note>
      {failed && <Notice tone="danger">{failure(failed, tc("error"))}</Notice>}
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
      {home.canMake && (
        <Card>
          <Label>{t("make.title")}</Label>
          <Note>{t("make.about")}</Note>
          <Actions>
            <Button small label={t("make.title")} onPress={() => router.push("/layout-make")} />
          </Actions>
        </Card>
      )}
      {home.mine.map((one) => {
        const layout = onPhone(layoutFrom(ownChoice(one), madeOf(one.settings), one.name));
        const current = layout.id === home.layout.id;
        const act = (label: string, onPress: () => void) => (
          <Button
            small
            kind="plain"
            label={label}
            accessibilityLabel={`${label}: ${one.name}`}
            onPress={onPress}
          />
        );
        return (
          <Card key={layout.id} style={current ? { borderColor: theme.accent, borderWidth: 2 } : undefined}>
            <Head name={one.name} current={current} />
            <View style={styles.body}>
              <LayoutPicture layout={layout} width={112} name={one.name} />
              <View style={styles.words}>
                <Note>{t("make.ownHint")}</Note>
                {!current && (
                  <Button
                    small
                    label={t("choose")}
                    accessibilityLabel={`${t("choose")}: ${one.name}`}
                    onPress={() => home.choose(layout.id)}
                  />
                )}
              </View>
            </View>
            <Actions>
              {act(t("make.change"), () => router.push({ pathname: "/layout-make", params: { id: one.id } }))}
              {act(t("make.copy"), () => router.push({ pathname: "/layout-make", params: { from: one.id } }))}
              {act(t("make.delete"), () => askForget(one.id, one.name))}
            </Actions>
          </Card>
        );
      })}
      {PHONES.map((layout) => {
        const current = layout.id === home.layout.id;
        return (
          <Card key={layout.id} style={current ? { borderColor: theme.accent, borderWidth: 2 } : undefined}>
            <Head name={t(`names.${layout.id}`)} current={current} />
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
          <Note>{t("sameAs", { name: nameOf(home.followed) })}</Note>
          <Button kind="plain" label={t("follow")} onPress={() => home.choose(SAME)} />
        </>
      )}
      {/* One somebody made says it itself. */}
      {!home.layout.made && (
        <Option label={t("sphere")} help={own("sphereHelp")} on={home.sphere} onChange={home.showSphere} />
      )}
      <Option label={t("preview")} help={own("previewHelp")} on={home.preview} onChange={home.showPreview} />
    </Screen>
  );
}

function Head({ name, current }: { name: string; current: boolean }) {
  const t = useTranslations("shared.layout");
  const theme = useTheme();
  return (
    <View style={styles.head}>
      <View style={styles.name}>
        <Label>{name}</Label>
      </View>
      {current && (
        <View style={[styles.badge, { backgroundColor: mix(theme.accent, theme.surface, 0.16) }]}>
          <Icon name="check" size={14} width={2.4} color={theme.accent} />
          <Text style={[styles.current, { color: theme.accent }]}>{t("current")}</Text>
        </View>
      )}
    </View>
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
