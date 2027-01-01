/**
 * The name, the symbol, the colour and the picture of a page. A new one is made one thing at a time, as on the web: what it
 * begins with, its name and its look, then a picture for who wants one.
 */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { startIcon, startsFor, startTiles, type Start } from "@bragnan/client/pages";
import { pictureChange, pictureOf } from "@bragnan/client/pagePicture";
import { useMe, useSavePage, useSetPicture, type Page } from "@/pages";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Button, Field, Note, Notice, Screen } from "../kit";
import { useWayBack } from "../ListMenu";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { AskForPage } from "./AskForPage";
import { ColourChoice, Miniature, Symbol, useTone } from "./looks";
import { PictureFields } from "./PictureFields";
import { Steps } from "./Steps";
import { SYMBOLS } from "./symbols";

/** What a new page begins with: something ready, or what one asks of Bragnan. */
type Begins = Start | "ask";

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
  const me = useMe();
  const asks = !!me?.role.capabilities.includes("ask");
  const [chosen, setChosen] = useState<Begins | null>(start ?? null);
  const begins: Start = chosen === null || chosen === "ask" ? "blank" : chosen;
  /** The step of a new page. */
  const [at, setAt] = useState(start ? 1 : 0);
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
  // What it began with is decided once it is made.
  useWayBack(!page && at > (made ? 1 : 0) ? () => setAt(at - 1) : null);
  const choose = (to: Begins) => {
    setChosen(to);
    setAt(1);
  };

  const fields = (
    <>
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
    </>
  );
  const picture = (
    <PictureFields
      page={page}
      tiles={page ? page.tiles : startTiles(begins, me)}
      colour={colour}
      choice={behind}
      onChange={setBehind}
    />
  );
  const wrong = failed && <Notice tone="danger">{failure(failed)}</Notice>;
  const done = (
    <Button
      label={page ? tc("save") : t("form.make")}
      disabled={!name.trim()}
      busy={save.isPending || put.isPending}
      onPress={() => void keep()}
    />
  );
  if (page)
    return (
      <Screen>
        {fields}
        {picture}
        {wrong}
        <Actions>
          <Button kind="neutral" label={tc("cancel")} onPress={onClose} />
          {done}
        </Actions>
      </Screen>
    );

  const back = <Button kind="neutral" label={tc("back")} onPress={() => setAt(at - 1)} />;
  return (
    // Each step is seen from its top.
    <Screen key={at}>
      <Steps
        label={t("steps.label")}
        steps={
          chosen === "ask"
            ? [t("steps.begin"), t("steps.wish")]
            : [t("steps.begin"), t("steps.looks"), t("steps.picture")]
        }
        at={at}
        onStep={(to) => (to > 0 || !made) && setAt(to)}
      />
      {at === 0 && (
        <View style={styles.starts}>
          <Note>{t("starts.about")}</Note>
          {asks && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={`${t("starts.ask.name")}. ${t("starts.ask.about")}`}
              onPress={() => choose("ask")}
              style={[
                styles.start,
                styles.ask,
                {
                  borderColor: chosen === "ask" ? theme.accent : theme.line,
                  backgroundColor: theme.surface,
                },
              ]}
            >
              <View style={[styles.mark, { backgroundColor: mix(theme.accent, theme.surface, 0.14) }]}>
                <Icon name="spark" color={theme.accent} size={22} />
              </View>
              <View style={styles.said}>
                <Text style={[styles.label, { color: theme.text }]}>{t("starts.ask.name")}</Text>
                <Note>{t("starts.ask.about")}</Note>
              </View>
            </Pressable>
          )}
          {startsFor(me).map((s) => (
            <Pressable
              key={s}
              accessibilityRole="button"
              accessibilityState={{ selected: s === chosen }}
              accessibilityLabel={`${t(`starts.${s}.name`)}. ${t(`starts.${s}.about`)}`}
              onPress={() => choose(s)}
              style={[
                styles.start,
                { borderColor: s === chosen ? theme.accent : theme.line, backgroundColor: theme.surface },
              ]}
            >
              <View style={styles.picture}>
                <Miniature tiles={startTiles(s, me)} />
              </View>
              <View style={styles.said}>
                <Text style={[styles.label, { color: theme.text }]}>{t(`starts.${s}.name`)}</Text>
                <Note>{t(`starts.${s}.about`)}</Note>
              </View>
            </Pressable>
          ))}
        </View>
      )}
      {at === 1 && chosen === "ask" && (
        <>
          <AskForPage />
          <Actions>{back}</Actions>
        </>
      )}
      {at === 1 && chosen !== "ask" && (
        <>
          {fields}
          {wrong}
          {done}
          <Actions>
            {!made && back}
            <Button
              kind="light"
              icon="picture"
              label={t("steps.addPicture")}
              disabled={!name.trim()}
              onPress={() => setAt(2)}
            />
          </Actions>
        </>
      )}
      {at === 2 && (
        <>
          {picture}
          {wrong}
          <Actions>
            {back}
            {done}
          </Actions>
        </>
      )}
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
  ask: { padding: 12 },
  mark: { width: 42, height: 42, borderRadius: 12, alignItems: "center", justifyContent: "center" },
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
