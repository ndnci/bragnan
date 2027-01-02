/** Lists to choose from and dates, in a sheet at the bottom of the screen. */
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { addMonths, utc, weeksOf } from "@bragnan/client/calendar";
import { fold } from "@bragnan/client/table";
import { Button, Label } from "./kit";
import { Sheet } from "./Sheet";
import { useTheme } from "./theme";
import { Text, TextInput } from "@/ui/Text";

/** From this many options, the list has its own search, as on the web. */
export const SEARCH_FROM = 7;

export interface PickOption {
  value: string;
  label: string;
  /** A second line: what it is, what it costs. */
  note?: string;
  /** Cannot be chosen; its note says why. */
  disabled?: boolean;
  /** What shows it, before its name. */
  mark?: ReactNode;
}

/** A field that opens a list: one answer, or several with `many`. `titled`: its label is above it, where what is chosen does not say it. */
export function Pick({
  label,
  titled = false,
  options,
  chosen,
  many = false,
  onChange,
}: {
  label: string;
  titled?: boolean;
  options: PickOption[];
  chosen: string[];
  many?: boolean;
  onChange: (chosen: string[]) => void;
}) {
  const said = options.filter((o) => chosen.includes(o.value)).map((o) => o.label);
  const list = (
    <Opener label={label} value={said.join(", ")} done={many}>
      {(close) => (
        <PickList
          options={options}
          chosen={chosen}
          many={many}
          onPick={(value) => {
            if (many)
              return onChange(
                chosen.includes(value) ? chosen.filter((c) => c !== value) : [...chosen, value],
              );
            onChange([value]);
            close();
          }}
        />
      )}
    </Opener>
  );
  if (!titled) return list;
  return (
    <View style={styles.titled}>
      <Label>{label}</Label>
      {list}
    </View>
  );
}

/** The options of a list, with its own search when they are many. */
export function PickList({
  options,
  chosen,
  many = false,
  onPick,
}: {
  options: PickOption[];
  chosen: string[];
  many?: boolean;
  onPick: (value: string) => void;
}) {
  const t = useTranslations("pick");
  const theme = useTheme();
  const [search, setSearch] = useState("");
  const words = fold(search).split(/\s+/).filter(Boolean);
  const shown = options.filter((o) => words.every((w) => fold(`${o.label} ${o.note ?? ""}`).includes(w)));
  return (
    <>
      {options.length >= SEARCH_FROM && (
        <TextInput
          value={search}
          onChangeText={setSearch}
          placeholder={t("search")}
          accessibilityLabel={t("search")}
          placeholderTextColor={theme.muted}
          style={[styles.search, { color: theme.text, borderColor: theme.line }]}
        />
      )}
      <ScrollView keyboardShouldPersistTaps="handled" style={styles.options}>
        {shown.map((o) => {
          const on = chosen.includes(o.value);
          return (
            <Pressable
              key={o.value}
              accessibilityRole={many ? "checkbox" : "radio"}
              accessibilityState={{ checked: on, disabled: o.disabled }}
              disabled={o.disabled}
              onPress={() => onPick(o.value)}
              style={[styles.option, { borderColor: theme.line }]}
            >
              {o.mark}
              <View style={styles.said}>
                <Text
                  style={[styles.text, { color: on ? theme.accent : o.disabled ? theme.muted : theme.text }]}
                >
                  {o.label}
                </Text>
                {o.note && <Text style={[styles.under, { color: theme.muted }]}>{o.note}</Text>}
              </View>
              {on && <Text style={[styles.text, { color: theme.accent }]}>✓</Text>}
            </Pressable>
          );
        })}
        {shown.length === 0 && <Text style={[styles.text, { color: theme.muted }]}>{t("nothing")}</Text>}
      </ScrollView>
    </>
  );
}

/** A field whose list comes from the instance, by what is typed: `nothing` says why it is empty. */
export function PickFound({
  label,
  value,
  options,
  nothing,
  more,
  searching,
  onSearch,
  onPick,
}: {
  label: string;
  /** The name of what is chosen. */
  value: string;
  options: PickOption[];
  nothing: string;
  /** The instance is being asked: said in the place of `nothing`, with what was typed and not asked yet. */
  searching?: boolean;
  /** Another way to look for what is typed, at the end of the list. */
  more?: { label: string; run: () => void };
  /** What is typed, once the person has stopped for an instant. */
  onSearch: (words: string) => void;
  onPick: (value: string) => void;
}) {
  const t = useTranslations("pick");
  const theme = useTheme();
  const [typed, setTyped] = useState("");
  /** What the list was last asked for. */
  const [asked, setAsked] = useState("");
  const said = useRef(onSearch);
  useEffect(() => {
    said.current = onSearch;
  });
  useEffect(() => {
    const soon = setTimeout(() => {
      setAsked(typed.trim());
      said.current(typed.trim());
    }, 250);
    return () => clearTimeout(soon);
  }, [typed]);
  const waits = searching !== undefined && (searching || typed.trim() !== asked);
  return (
    <Opener label={label} value={value} onClose={() => setTyped("")}>
      {(close) => (
        <>
          <View style={[styles.search, styles.found, { borderColor: theme.line }]}>
            <TextInput
              value={typed}
              onChangeText={setTyped}
              autoFocus
              placeholder={t("search")}
              accessibilityLabel={t("search")}
              placeholderTextColor={theme.muted}
              style={[styles.typed, { color: theme.text }]}
            />
            {waits && <ActivityIndicator size="small" color={theme.muted} />}
          </View>
          <ScrollView keyboardShouldPersistTaps="handled" style={styles.options}>
            {options.map((o) => (
              <Pressable
                key={o.value}
                accessibilityRole="button"
                accessibilityState={{ disabled: o.disabled }}
                disabled={o.disabled}
                onPress={() => {
                  onPick(o.value);
                  close();
                }}
                style={[styles.option, { borderColor: theme.line }]}
              >
                <View style={styles.said}>
                  <Text style={[styles.text, { color: o.disabled ? theme.muted : theme.text }]}>
                    {o.label}
                  </Text>
                  {o.note && <Text style={[styles.under, { color: theme.muted }]}>{o.note}</Text>}
                </View>
              </Pressable>
            ))}
            {options.length === 0 && (
              <Text
                accessibilityLiveRegion="polite"
                testID={waits ? "pick-searching" : undefined}
                style={[styles.text, { color: theme.muted }]}
              >
                {waits ? t("searching") : nothing}
              </Text>
            )}
            {more && !waits && (
              <Pressable accessibilityRole="button" onPress={more.run} style={styles.option}>
                <Text style={[styles.text, { color: theme.accent }]}>{more.label}</Text>
              </Pressable>
            )}
          </ScrollView>
        </>
      )}
    </Opener>
  );
}

/** A day, as `YYYY-MM-DD`, chosen in its month. */
export function PickDate({
  label,
  value,
  clearable = false,
  onChange,
}: {
  label: string;
  value: string;
  /** There can be none: an empty text is given then. */
  clearable?: boolean;
  onChange: (value: string) => void;
}) {
  const t = useTranslations("pick");
  const theme = useTheme();
  const format = useFormatter();
  const locale = useLocale();
  const now = new Date();
  const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  const [month, setMonth] = useState((value || today).slice(0, 7));
  const weeks = weeksOf(month, locale === "en" ? 0 : 1);
  const say = (day: string) => format.dateTime(utc(day), { dateStyle: "full", timeZone: "UTC" });
  return (
    <Opener label={label} value={value && say(value)}>
      {(close) => (
        <>
          <View style={styles.months}>
            <Button
              kind="plain"
              label="‹"
              accessibilityLabel={t("monthBefore")}
              onPress={() => setMonth(addMonths(month, -1))}
            />
            <Text
              accessibilityLiveRegion="polite"
              style={[styles.text, styles.strong, { color: theme.text }]}
            >
              {format.dateTime(utc(`${month}-01`), { month: "long", year: "numeric", timeZone: "UTC" })}
            </Text>
            <Button
              kind="plain"
              label="›"
              accessibilityLabel={t("monthAfter")}
              onPress={() => setMonth(addMonths(month, 1))}
            />
          </View>
          <View style={styles.week}>
            {weeks[0]!.map((day) => (
              <Text key={day} style={[styles.day, { color: theme.muted }]}>
                {format.dateTime(utc(day), { weekday: "narrow", timeZone: "UTC" })}
              </Text>
            ))}
          </View>
          {weeks.map((week) => (
            <View key={week[0]} style={styles.week}>
              {week.map((day) => {
                const on = day === value;
                return (
                  <Pressable
                    key={day}
                    accessibilityRole="button"
                    accessibilityLabel={say(day)}
                    accessibilityState={{ selected: on }}
                    onPress={() => {
                      onChange(day);
                      close();
                    }}
                    style={[styles.press, on && { backgroundColor: theme.accent }]}
                  >
                    <Text
                      style={[
                        styles.day,
                        { color: on ? theme.accentText : theme.text },
                        day === today && styles.strong,
                        day.slice(0, 7) !== month && styles.pale,
                      ]}
                    >
                      {Number(day.slice(8))}
                    </Text>
                  </Pressable>
                );
              })}
            </View>
          ))}
          {clearable && value !== "" && (
            <Button
              kind="plain"
              label={t("noDay")}
              onPress={() => {
                onChange("");
                close();
              }}
            />
          )}
        </>
      )}
    </Opener>
  );
}

/** What is chosen, and the sheet it opens. */
function Opener({
  label,
  value,
  done = false,
  onClose,
  children,
}: {
  label: string;
  value: string;
  /** With a button to say one has finished, where a press does not close it. */
  done?: boolean;
  onClose?: () => void;
  children: (close: () => void) => ReactNode;
}) {
  const t = useTranslations("pick");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const close = () => {
    setOpen(false);
    onClose?.();
  };
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityValue={{ text: value || t("choose") }}
        onPress={() => setOpen(true)}
        style={[styles.field, { borderColor: theme.line, backgroundColor: theme.surface }]}
      >
        <Text style={[styles.text, styles.grow, { color: value ? theme.text : theme.muted }]}>
          {value || t("choose")}
        </Text>
        <Text style={{ color: theme.muted }}>▾</Text>
      </Pressable>
      <Sheet open={open} title={label} close={t(done ? "done" : "close")} onClose={close}>
        {children(close)}
      </Sheet>
    </>
  );
}

const styles = StyleSheet.create({
  titled: { gap: 6 },
  text: { fontSize: 16, lineHeight: 22 },
  said: { flex: 1, gap: 2 },
  under: { fontSize: 13, lineHeight: 18 },
  strong: { fontWeight: "700" },
  grow: { flex: 1 },
  field: {
    minHeight: 44,
    flexDirection: "row",
    alignItems: "center",
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 12,
    gap: 8,
  },
  search: { minHeight: 44, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 16 },
  found: { flexDirection: "row", alignItems: "center", gap: 8 },
  typed: { flex: 1, minHeight: 42, fontSize: 16, padding: 0 },
  options: { flexGrow: 0 },
  option: {
    minHeight: 48,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 12,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
  months: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 10 },
  week: { flexDirection: "row" },
  press: { flex: 1, minHeight: 42, borderRadius: 21, justifyContent: "center" },
  day: { flex: 1, textAlign: "center", textAlignVertical: "center", fontSize: 15, lineHeight: 42 },
  pale: { opacity: 0.4 },
});
