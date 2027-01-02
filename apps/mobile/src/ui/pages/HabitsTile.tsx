/** What somebody wants to do each day, or some days of a week (ADR-0304): the same as on the web. */
import { Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { utc, weekStartOf } from "@bragnan/client/calendar";
import { habitsOf, MOST_HABITS, timesOf, type Habit } from "@bragnan/client/habits";
import { localDay } from "@bragnan/client/health";
import { ITEM_WORDS, type TileConfig, type TileItem } from "@bragnan/client/pages";
import { usePageHabits, useTickHabit, type Page, type PageTile } from "@/pages";
import { Icon } from "../icons";
import { Actions, Button, Field, IconButton, Label, Note } from "../kit";
import { Pick } from "../Pick";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";
import { Failed } from "./parts";
import { useTick } from "./small";
import { TileSkeleton } from "./Waiting";

/** The days they did are theirs: nobody else who sees the page reads them. */
export function HabitsTile({
  page,
  tile,
  config,
  tone,
}: {
  page: Page;
  tile: PageTile;
  config: TileConfig;
  tone: string;
}) {
  const locale = useLocale();
  const today = localDay(new Date(useTick(60_000)));
  const days = usePageHabits(page.id, tile.id);
  const tick = useTickHabit(page.id, tile.id);
  if (days.isError && !days.data) return <Failed error={days.error} />;
  if (!days.data) return <TileSkeleton kind="habits" />;
  return (
    <View style={styles.all}>
      {tick.isError && <Failed error={tick.error} />}
      {habitsOf(config, days.data.days, today, weekStartOf(locale)).map((habit) => (
        <OneHabit
          key={habit.id}
          habit={habit}
          today={today}
          tone={tone}
          onTick={(day, on) => tick.mutate({ item: habit.id, day, on })}
        />
      ))}
    </View>
  );
}

function OneHabit({
  habit,
  today,
  tone,
  onTick,
}: {
  habit: Habit;
  today: string;
  tone: string;
  onTick: (day: string, on: boolean) => void;
}) {
  const t = useTranslations("shared.pages.habits");
  const theme = useTheme();
  const format = useFormatter();
  const daily = habit.times === 7;
  const said = [
    !daily && t("count", { count: habit.count, times: habit.times }),
    habit.streak > 0 && t(daily ? "days" : "weeks", { count: habit.streak }),
  ].filter(Boolean);
  return (
    <View style={styles.habit}>
      <View style={styles.head}>
        <Text style={[styles.name, { color: theme.text }]}>{habit.text}</Text>
        <Text style={[styles.count, { color: theme.muted }]}>{said.join(" · ")}</Text>
      </View>
      <View style={styles.week}>
        {habit.week.map(({ day, done, ahead }) => {
          const named = format.dateTime(utc(day), {
            weekday: "long",
            day: "numeric",
            month: "long",
            timeZone: "UTC",
          });
          return (
            <Pressable
              key={day}
              accessibilityRole="checkbox"
              accessibilityLabel={t("day", { name: habit.text, day: named })}
              accessibilityHint={ahead ? t("ahead", { day: named }) : undefined}
              accessibilityState={{ checked: done, disabled: ahead }}
              disabled={ahead}
              onPress={() => onTick(day, !done)}
              style={[styles.around, day === today && { borderColor: mix(tone, theme.surface, 0.55) }]}
            >
              <View
                style={[
                  styles.day,
                  { backgroundColor: done ? tone : mix(tone, theme.surface, 0.13) },
                  ahead && styles.ahead,
                ]}
              >
                {done ? (
                  <Icon name="check" color={theme.surface} size={17} width={2.6} />
                ) : (
                  <Text style={[styles.letter, { color: theme.muted }]}>
                    {format.dateTime(utc(day), { weekday: "narrow", timeZone: "UTC" })}
                  </Text>
                )}
              </View>
            </Pressable>
          );
        })}
      </View>
    </View>
  );
}

const NEW: TileItem = { text: "" };

/** The habits, and how many days of a week each of them is for. */
export function HabitFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.habits");
  const theme = useTheme();
  const items = config.items?.length ? config.items : [NEW];
  const put = (now: TileItem[]) => onChange({ ...config, items: now });
  const change = (i: number, item: TileItem) => put(items.map((x, n) => (n === i ? item : x)));
  return (
    <View style={styles.fields}>
      <Label>{t("title")}</Label>
      <Note>{t("about")}</Note>
      {items.map((item, i) => (
        <View key={item.id ?? `new-${i}`} style={[styles.one, { borderColor: theme.line }]}>
          <View style={styles.between}>
            <View style={styles.grow}>
              <Field
                label={t("name", { n: i + 1 })}
                placeholder={t("nameHint")}
                maxLength={ITEM_WORDS}
                value={item.text}
                onChangeText={(text) => change(i, { ...item, text })}
              />
            </View>
            {items.length > 1 && (
              <IconButton
                icon="trash"
                label={t("remove", { n: i + 1 })}
                onPress={() => put(items.filter((_, n) => n !== i))}
              />
            )}
          </View>
          <Pick
            label={t("often", { n: i + 1 })}
            options={[7, 6, 5, 4, 3, 2, 1].map((n) => ({ value: `${n}`, label: t("times", { count: n }) }))}
            chosen={[`${timesOf(item)}`]}
            onChange={([n]) => {
              const { times: _, ...rest } = item;
              change(i, !n || n === "7" ? rest : { ...rest, times: Number(n) });
            }}
          />
        </View>
      ))}
      {items.length < MOST_HABITS && (
        <Actions>
          <Button small kind="light" icon="plus" label={t("add")} onPress={() => put([...items, NEW])} />
        </Actions>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 16, paddingTop: 2 },
  habit: { gap: 5 },
  head: { flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", gap: 12 },
  name: { flexShrink: 1, fontSize: 15, lineHeight: 21, fontWeight: "500" },
  count: { fontSize: 12, lineHeight: 17, fontVariant: ["tabular-nums"] },
  // As wide as the words above: the ring of today stands around its day.
  week: { flexDirection: "row", marginHorizontal: -3 },
  around: { flex: 1, borderWidth: 2, borderColor: "transparent", borderRadius: 13, padding: 2 },
  day: { height: 38, borderRadius: 9, alignItems: "center", justifyContent: "center" },
  ahead: { opacity: 0.45 },
  letter: { fontSize: 13, lineHeight: 18 },
  fields: { gap: 8 },
  one: { borderWidth: 1, borderRadius: 14, padding: 10, gap: 8 },
  between: { flexDirection: "row", alignItems: "flex-end", gap: 8 },
  grow: { flex: 1 },
});
