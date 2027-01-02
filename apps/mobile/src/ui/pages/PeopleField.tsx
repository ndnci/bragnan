/** Who takes turns (ADR-0308), as on the web: everyone of the page or of a space, and people, one badge each, in their order. */
import { useEffect, useRef, useState } from "react";
import { ActivityIndicator, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { ITEM_WORDS, type TileConfig, type TileItem } from "@bragnan/client/pages";
import {
  chosenIn,
  isStranger,
  lineOf,
  looksOf,
  MOST_PEOPLE,
  peopleTyped,
  soughtIn,
  WHOLE_PAGE,
  withGroups,
  withMore,
  type PagePerson,
  type PersonLook,
} from "@bragnan/client/turns";
import { usePagePeople } from "@/pages";
import { Face } from "../Face";
import { Icon } from "../icons";
import { Button, Label, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { Sheet } from "../Sheet";
import { Text, TextInput } from "../Text";
import { mix, useTheme } from "../theme";
import type { Part } from "./fields";

/** How long a search waits for the rest of what is typed, and how many it shows over the keyboard. */
const TYPING_MS = 250;
const SHOWN = 6;

export function PeopleField({ page, was, config, onChange }: Part & { page: string; was: TileConfig }) {
  const t = useTranslations("shared.pages.turns");
  const tl = useTranslations("shared.pages.lines");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const offered = usePagePeople(page);
  const field = useRef<TextInput>(null);
  const [typed, setTyped] = useState("");
  /** Found by a search: the list of everyone may not have them. */
  const [picked, setPicked] = useState<PagePerson[]>([]);
  /** The badge that was pressed. */
  const [pressed, setPressed] = useState<number | null>(null);
  const { said, account } = soughtIn(typed);
  const sought = account || said !== "";
  const [asked, setAsked] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setAsked(said), TYPING_MS);
    return () => clearTimeout(timer);
  }, [said]);
  const found = usePagePeople(page, asked, sought);
  const searching = sought && (asked !== said || found.isFetching);

  const groups = config.with ?? [];
  const people = config.items ?? [];
  const chosen = chosenIn(people);
  const brought = people.filter((p) => p.group);
  const change = (now: TileItem[], whole = groups) =>
    onChange({
      ...config,
      with: whole.length ? whole : undefined,
      items: withGroups(now, was.items ?? [], whole, offered.data),
    });
  const looks = looksOf(offered.data?.page, ...(offered.data?.spaces ?? []).map((s) => s.people), picked);
  const lookOf = (p: TileItem) => (p.user ? looks.get(p.user) : undefined);
  const sections = sought
    ? [{ id: WHOLE_PAGE, name: t("ofPage"), people: found.data?.page ?? [] }, ...(found.data?.spaces ?? [])]
        .map((s) => ({
          ...s,
          people: s.people.filter((p) => !chosen.some((c) => c.user === p.user)).slice(0, SHOWN),
        }))
        .filter((s) => s.people.length > 0)
    : [];
  /** What is typed or pasted becomes badges; an `@` that names nobody stays in the field until it is left (`all`). */
  const take = (words: string, all = false) => {
    const { people: named, left } = peopleTyped(words, offered.data);
    const more = all && left ? [...named, { text: left }] : named;
    if (more.length) change(withMore(chosen, more));
    setTyped(all ? "" : left);
  };
  const pick = (who: PagePerson) => {
    setPicked([...picked, who]);
    change(withMore(chosen, [lineOf(who)]));
    setTyped("");
  };
  const move = (from: number, to: number) => {
    const now = [...chosen];
    now.splice(to, 0, ...now.splice(from, 1));
    change(now);
    setPressed(null);
  };
  const stranger = people.find(isStranger);
  const one = pressed === null ? undefined : chosen[pressed];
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
        onChange={(whole) => change(chosen, whole)}
      />
      <Note>{t("groupsAbout")}</Note>
      {brought.length > 0 && (
        <View style={styles.brought}>
          <Note>{t("brought")}</Note>
          <View style={styles.badges}>
            {brought.map((p) => (
              <PersonBadge key={p.user} person={p} look={lookOf(p)} />
            ))}
          </View>
        </View>
      )}
      <View style={styles.field}>
        <Label>{t("people")}</Label>
        <Pressable
          accessible={false}
          onPress={() => field.current?.focus()}
          style={[styles.box, { borderColor: theme.line, backgroundColor: theme.surface }]}
        >
          {chosen.map((p, i) => (
            <PersonBadge
              key={`${i}:${p.user ?? p.id ?? p.text}`}
              person={p}
              look={lookOf(p)}
              onPress={() => setPressed(i)}
              onRemove={() => change(chosen.filter((_, k) => k !== i))}
            />
          ))}
          <TextInput
            ref={field}
            accessibilityLabel={t("people")}
            placeholder={t("nameHint")}
            placeholderTextColor={theme.muted}
            submitBehavior="submit"
            returnKeyType="done"
            autoCorrect={false}
            value={typed}
            onChangeText={(now) => (/[\n,;]/.test(now) ? take(now) : setTyped(now))}
            onSubmitEditing={() => take(typed)}
            onBlur={() => take(typed, true)}
            onKeyPress={(e) => {
              if (e.nativeEvent.key === "Backspace" && !typed && chosen.length) change(chosen.slice(0, -1));
            }}
            style={[styles.typed, { color: theme.text }]}
          />
        </Pressable>
      </View>
      {sought && (
        <View style={[styles.list, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          {!account && (
            <Pressable
              accessibilityRole="button"
              onPress={() => take(said)}
              style={({ pressed }) => [styles.one, pressed && { backgroundColor: theme.line }]}
            >
              <View style={[styles.plus, { borderColor: theme.line }]}>
                <Icon name="plus" color={theme.muted} size={15} />
              </View>
              <View style={styles.grow}>
                <Text style={[styles.name, { color: theme.text }]}>{t("addName", { name: said })}</Text>
                <Note>{t("addNameAbout")}</Note>
              </View>
            </Pressable>
          )}
          {sections.map((s) => (
            <View key={s.id}>
              <View style={styles.head}>
                <Note>{s.name}</Note>
              </View>
              {s.people.map((p) => (
                <Pressable
                  key={p.user}
                  accessibilityRole="button"
                  onPress={() => pick(p)}
                  style={({ pressed }) => [styles.one, pressed && { backgroundColor: theme.line }]}
                >
                  <Face name={p.name} look={p.avatar} size={30} />
                  <Text style={[styles.name, styles.grow, { color: theme.text }]}>{p.name}</Text>
                </Pressable>
              ))}
            </View>
          ))}
          {sections.length === 0 && (searching || account) && (
            <View style={styles.one}>
              {searching ? <ActivityIndicator /> : <Note>{t("noneFound")}</Note>}
            </View>
          )}
        </View>
      )}
      <Note>{t("peopleAboutPhone")}</Note>
      {people.length > MOST_PEOPLE && <Notice>{tl("many", { max: MOST_PEOPLE })}</Notice>}
      {people.some((p) => p.text.length > ITEM_WORDS) && <Notice>{tl("long", { max: ITEM_WORDS })}</Notice>}
      {stranger && <Notice>{t("nobody", { name: stranger.text })}</Notice>}
      <Sheet
        scrolls
        open={!!one}
        title={one?.text ?? ""}
        close={tp("close")}
        onClose={() => setPressed(null)}
      >
        {one && pressed !== null && (
          <View style={styles.ways}>
            {one.gone && <Notice>{t("gone", { name: one.text })}</Notice>}
            {pressed > 0 && (
              <Button
                kind="neutral"
                icon="up"
                label={t("earlier")}
                onPress={() => move(pressed, pressed - 1)}
              />
            )}
            {pressed < chosen.length - 1 && (
              <Button
                kind="neutral"
                icon="down"
                label={t("later")}
                onPress={() => move(pressed, pressed + 1)}
              />
            )}
            <Button
              kind="neutral"
              icon="close"
              label={t("takeOff")}
              onPress={() => {
                change(chosen.filter((_, k) => k !== pressed));
                setPressed(null);
              }}
            />
          </View>
        )}
      </Sheet>
    </>
  );
}

/** Somebody who takes turns: tinted with an account, grey when it is closed or out of reach. Those of a group are not pressed. */
function PersonBadge({
  person,
  look,
  onPress,
  onRemove,
}: {
  person: TileItem;
  look?: PersonLook;
  onPress?: () => void;
  onRemove?: () => void;
}) {
  const t = useTranslations("shared.pages.turns");
  const theme = useTheme();
  const wrong = isStranger(person);
  const tinted = !!person.user && !person.gone;
  return (
    <View
      style={[
        styles.badge,
        {
          borderColor: wrong ? theme.danger : tinted ? "transparent" : theme.line,
          borderStyle: person.gone ? "dashed" : "solid",
          backgroundColor: tinted ? mix(theme.accent, theme.surface, 0.14) : theme.surface,
        },
        !onRemove && styles.alone,
      ]}
    >
      <Pressable
        accessible
        accessibilityRole={onPress ? "button" : undefined}
        accessibilityLabel={onPress ? t("change", { name: person.text }) : person.text}
        disabled={!onPress}
        onPress={onPress}
        style={styles.person}
      >
        {person.gone ? (
          <View style={[styles.closed, { backgroundColor: theme.line }]}>
            <Icon name="person" color={theme.muted} size={14} />
          </View>
        ) : (
          <Face name={person.text} look={look} size={24} />
        )}
        <Text
          numberOfLines={1}
          style={[
            styles.called,
            { color: wrong ? theme.danger : person.gone ? theme.muted : theme.text },
            person.gone && styles.struck,
          ]}
        >
          {person.text}
        </Text>
      </Pressable>
      {onRemove && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t("takeOffWho", { name: person.text })}
          hitSlop={8}
          onPress={onRemove}
          style={styles.off}
        >
          <Icon name="close" color={theme.muted} size={14} />
        </Pressable>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  box: {
    minHeight: 52,
    flexDirection: "row",
    flexWrap: "wrap",
    alignItems: "center",
    alignContent: "flex-start",
    gap: 7,
    borderWidth: 1,
    borderRadius: 12,
    padding: 9,
  },
  typed: { flexGrow: 1, minWidth: 130, height: 34, fontSize: 16, padding: 0, paddingStart: 2 },
  brought: { gap: 6 },
  badges: { flexDirection: "row", flexWrap: "wrap", gap: 7 },
  badge: {
    maxWidth: "100%",
    height: 34,
    flexDirection: "row",
    alignItems: "center",
    borderWidth: 1,
    borderRadius: 17,
    paddingLeft: 4,
  },
  alone: { paddingRight: 11 },
  person: { flexShrink: 1, height: 32, flexDirection: "row", alignItems: "center", gap: 7 },
  closed: { width: 24, height: 24, borderRadius: 12, alignItems: "center", justifyContent: "center" },
  called: { flexShrink: 1, fontSize: 15, lineHeight: 21, fontWeight: "500" },
  struck: { textDecorationLine: "line-through" },
  off: { width: 30, height: 32, alignItems: "center", justifyContent: "center" },
  list: { borderWidth: 1, borderRadius: 12, overflow: "hidden", paddingVertical: 4 },
  head: { paddingHorizontal: 12, paddingTop: 8 },
  one: {
    minHeight: 46,
    flexDirection: "row",
    alignItems: "center",
    gap: 11,
    paddingHorizontal: 12,
    paddingVertical: 7,
  },
  plus: {
    width: 30,
    height: 30,
    borderRadius: 15,
    borderWidth: 1,
    borderStyle: "dashed",
    alignItems: "center",
    justifyContent: "center",
  },
  grow: { flex: 1 },
  name: { fontSize: 15, lineHeight: 21 },
  ways: { gap: 10 },
});
