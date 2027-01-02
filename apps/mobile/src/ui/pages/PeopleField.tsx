/** Who takes turns (ADR-0308), as on the web: everyone of the page or of a space, and names, where an `@` finds an account. */
import { useEffect, useState } from "react";
import { ActivityIndicator, Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { ITEM_WORDS, type TileConfig } from "@bragnan/client/pages";
import {
  mentionAt,
  MOST_PEOPLE,
  peopleIn,
  strangers,
  WHOLE_PAGE,
  writtenPeople,
  type PagePerson,
} from "@bragnan/client/turns";
import { usePagePeople } from "@/pages";
import { Field, Label, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { Text } from "../Text";
import { useTheme } from "../theme";
import type { Part } from "./fields";

/** How long a search waits for the rest of what is typed, and how many it shows over the keyboard. */
const TYPING_MS = 250;
const SHOWN = 6;

export function PeopleField({ page, was, config, onChange }: Part & { page: string; was: TileConfig }) {
  const t = useTranslations("shared.pages.turns");
  const tl = useTranslations("shared.pages.lines");
  const theme = useTheme();
  const format = useFormatter();
  const offered = usePagePeople(page);
  const [text, setText] = useState(() => writtenPeople(was.items ?? []));
  const [picked, setPicked] = useState<PagePerson[]>([]);
  const [at, setAt] = useState<number | null>(null);
  const mention = at === null ? null : mentionAt(text, Math.min(at, text.length));
  const said = mention?.said ?? "";
  const [asked, setAsked] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setAsked(said), TYPING_MS);
    return () => clearTimeout(timer);
  }, [said]);
  const found = usePagePeople(page, asked, mention !== null);

  const groups = config.with ?? [];
  const people = config.items ?? [];
  const change = (now: string, chosen = picked, whole = groups) =>
    onChange({
      ...config,
      with: whole.length ? whole : undefined,
      items: peopleIn(now, was.items ?? [], chosen, whole, offered.data),
    });
  const sections = [
    { id: WHOLE_PAGE, name: t("ofPage"), people: found.data?.page ?? [] },
    ...(found.data?.spaces ?? []),
  ]
    .map((s) => ({ ...s, people: s.people.slice(0, SHOWN) }))
    .filter((s) => s.people.length > 0);
  const pick = (who: PagePerson) => {
    if (!mention) return;
    const before = `${text.slice(0, mention.from)}@${who.name}\n`;
    const now = before + text.slice(mention.to).replace(/^\n/, "");
    const chosen = [...picked, who];
    setText(now);
    setPicked(chosen);
    setAt(before.length);
    change(now, chosen);
  };
  const brought = people.filter((p) => p.group).map((p) => p.text);
  const unknown = strangers(people)[0];
  return (
    <>
      <Pick
        titled
        many
        label={t("groups")}
        options={[
          { value: WHOLE_PAGE, label: t("everyonePage") },
          ...(offered.data?.spaces ?? []).map((s) => ({
            value: s.id,
            label: t("everyoneSpace", { space: s.name }),
          })),
        ]}
        chosen={groups}
        onChange={(whole) => change(text, picked, whole)}
      />
      <Note>{t("groupsAbout")}</Note>
      {brought.length > 0 && (
        <Note>{t("brought", { names: format.list(brought, { type: "conjunction" }) })}</Note>
      )}
      <Field
        multiline
        label={t("people")}
        value={text}
        onSelectionChange={(e) => setAt(e.nativeEvent.selection.end)}
        onBlur={() => setAt(null)}
        onChangeText={(now) => {
          // Where the cursor is comes just after: until then, it is where the text grew.
          setAt((was) => Math.max(0, (was ?? text.length) + now.length - text.length));
          setText(now);
          change(now);
        }}
      />
      {mention && (
        <View style={[styles.list, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          {sections.map((s) => (
            <View key={s.id}>
              <View style={styles.head}>
                <Label>{s.name}</Label>
              </View>
              {s.people.map((p) => (
                <Pressable
                  key={p.user}
                  accessibilityRole="button"
                  onPress={() => pick(p)}
                  style={({ pressed }) => [styles.one, pressed && { backgroundColor: theme.line }]}
                >
                  <Text style={[styles.name, { color: theme.text }]}>{p.name}</Text>
                </Pressable>
              ))}
            </View>
          ))}
          {sections.length === 0 && (
            <View style={styles.one}>
              {found.isFetching || asked !== said ? <ActivityIndicator /> : <Note>{t("noneFound")}</Note>}
            </View>
          )}
        </View>
      )}
      <Note>{t("peopleAbout")}</Note>
      {people.length > MOST_PEOPLE && <Notice>{tl("many", { max: MOST_PEOPLE })}</Notice>}
      {people.some((p) => p.text.length > ITEM_WORDS) && <Notice>{tl("long", { max: ITEM_WORDS })}</Notice>}
      {unknown && !mention && <Notice>{t("nobody", { name: unknown.text })}</Notice>}
    </>
  );
}

const styles = StyleSheet.create({
  list: { borderWidth: 1, borderRadius: 12, overflow: "hidden", paddingVertical: 4 },
  head: { paddingHorizontal: 12, paddingTop: 8 },
  one: { paddingHorizontal: 12, paddingVertical: 11 },
  name: { fontSize: 15, lineHeight: 21 },
});
