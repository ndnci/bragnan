/**
 * Making an arrangement of the home screen on the phone (ADR-0259): a list for each setting that means something here,
 * and what they give, drawn above them. Those of a wide screen stay as they were.
 */
import { useState } from "react";
import { StyleSheet, useColorScheme, View } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { ACCENTS, accentOn } from "@bragnan/client/accents";
import {
  layoutFrom,
  MADE,
  madeOf,
  madeText,
  onPhone,
  ownChoice,
  settled,
  zonesOf,
  phoneMade,
} from "@bragnan/client/layouts";
import { useLayout, useOwnLayouts } from "@/layout";
import { useFailure } from "@/ui/failure";
import { Actions, Button, Card, Field, Label, Note, Notice, Screen } from "@/ui/kit";
import { LayoutSketch } from "@/ui/LayoutSketch";
import { Pick } from "@/ui/Pick";
import { Segments } from "@/ui/Segments";

/** Those of this screen, in the order they are asked; the web app has the same (LayoutEditor.tsx). */
const ORDER = ["flow", "sphere", "greeting", "steps", "swipe", "text", "density", "sky", "colour"];

export default function MakeLayout() {
  const { id, from } = useLocalSearchParams<{ id?: string; from?: string }>();
  const home = useLayout();
  const start = home.mine.find((l) => l.id === (id ?? from));
  // The person's own arrangements are read first: what is changed starts from them.
  if ((id || from) && !start) return <Screen>{null}</Screen>;
  return <Editor key={start?.id ?? "new"} id={id} name={id ? start!.name : ""} settings={start?.settings} />;
}

function Editor({ id, name: before, settings }: { id?: string; name: string; settings?: string }) {
  const t = useTranslations("shared.layout");
  const tm = useTranslations("shared.layout.make");
  const colours = useTranslations("shared.accent");
  const tc = useTranslations("common");
  const router = useRouter();
  const failure = useFailure();
  const page = useColorScheme() === "dark" ? "dark" : "light";
  const home = useLayout();
  const { keep } = useOwnLayouts();
  const [name, setName] = useState(before);
  const [made, setMade] = useState(() => (settings ? madeOf(settings) : home.made));
  const [rest, setRest] = useState(false);

  const text = madeText(made);
  const twin = home.mine.find((l) => l.id !== id && l.settings === text);
  const unchanged = id !== undefined && name.trim() === before && settings === text;
  const missing = !name.trim();

  const set = (setting: string, value: string) => {
    setMade((was) => {
      const now: Record<string, string> = { ...was, [setting]: value };
      // An answer beside is beside a thread: one answer at a time takes it back.
      if (setting === "flow" && value === "one") now.answer = "here";
      return settled(now);
    });
    setRest(setting === "greeting");
  };
  const save = () =>
    keep.mutate(
      { id, name: name.trim(), settings: text },
      {
        onSuccess: (one) => {
          home.choose(ownChoice(one));
          router.back();
        },
      },
    );

  const shown = phoneMade(made);
  const drawn = { ...onPhone(layoutFrom("new", made)), zones: zonesOf(shown, { phone: true, rest }) };
  const own = made.colour === "mine" ? undefined : ACCENTS.find((a) => a.id === made.colour);
  return (
    <Screen>
      <Stack.Screen options={{ title: tm(id ? "titleChange" : "title") }} />
      <View style={styles.shown}>
        <LayoutSketch layout={drawn} width={150} accent={own && accentOn(own, page)} />
        <Segments
          label={tm("moments.label")}
          value={rest ? "rest" : "talk"}
          onChange={(v) => setRest(v === "rest")}
          options={[
            { value: "talk", label: tm("moments.talk") },
            { value: "rest", label: tm("moments.rest") },
          ]}
        />
      </View>
      <Field
        label={tm("name")}
        placeholder={tm("namePlaceholder")}
        maxLength={60}
        value={name}
        onChangeText={setName}
      />
      {ORDER.map((setting) => {
        const { values } = MADE.find((m) => m.id === setting)!;
        const label = tm(`settings.${setting}.label`);
        return (
          <Card key={setting}>
            <Label>{label}</Label>
            <Note>{tm(`settings.${setting}.help`)}</Note>
            <Pick
              label={label}
              // Nothing is side by side on a phone.
              options={values
                .filter((v) => !(setting === "sphere" && v === "side"))
                .map((value) => ({
                  value,
                  label:
                    setting === "colour" && value !== "mine"
                      ? colours(`names.${value}`)
                      : tm(`values.${setting}.${value}`),
                }))}
              chosen={[shown[setting]!]}
              onChange={([value]) => value && set(setting, value)}
            />
          </Card>
        );
      })}
      {twin && <Notice tone="warn">{tm("same", { name: twin.name })}</Notice>}
      {twin && (
        <Actions>
          <Button
            small
            kind="plain"
            label={tm("useIt", { name: twin.name })}
            onPress={() => {
              home.choose(ownChoice(twin));
              router.back();
            }}
          />
        </Actions>
      )}
      {keep.error && <Notice tone="danger">{failure(keep.error, tc("error"))}</Notice>}
      <Note>{missing ? tm("nameFirst") : unchanged ? tm("unchanged") : tm("saveInfo")}</Note>
      <Button
        label={tm("save")}
        accessibilityLabel={`${tm("save")}: ${name.trim() || t("make.title")}`}
        busy={keep.isPending}
        disabled={missing || unchanged || !!twin}
        onPress={save}
      />
    </Screen>
  );
}

const styles = StyleSheet.create({
  shown: { alignItems: "center", gap: 14 },
});
