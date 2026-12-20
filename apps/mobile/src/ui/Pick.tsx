/** Lists to choose from and dates, in a sheet at the bottom of the screen. */
import { useState, type ReactNode } from "react";
import { Modal, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { addMonths, utc, weeksOf } from "@bragnan/client/calendar";
import { fold } from "@bragnan/client/table";
import { Button } from "./kit";
import { useTheme } from "./theme";

/** From this many options, the list has its own search, as on the web. */
const SEARCH_FROM = 7;

export interface PickOption {
  value: string;
  label: string;
}

/** A field that opens a list: one answer, or several with `many`. */
export function Pick({
  label,
  options,
  chosen,
  many = false,
  onChange,
}: {
  label: string;
  options: PickOption[];
  chosen: string[];
  many?: boolean;
  onChange: (chosen: string[]) => void;
}) {
  const t = useTranslations("pick");
  const theme = useTheme();
  const [search, setSearch] = useState("");
  const words = fold(search).split(/\s+/).filter(Boolean);
  const shown = options.filter((o) => words.every((w) => fold(o.label).includes(w)));
  const said = options.filter((o) => chosen.includes(o.value)).map((o) => o.label);
  return (
    <Sheet label={label} value={said.join(", ")} onClose={() => setSearch("")} done={many}>
      {(close) => (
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
                  accessibilityState={{ checked: on }}
                  onPress={() => {
                    if (many)
                      return onChange(on ? chosen.filter((c) => c !== o.value) : [...chosen, o.value]);
                    onChange([o.value]);
                    close();
                  }}
                  style={[styles.option, { borderColor: theme.line }]}
                >
                  <Text style={[styles.text, { color: on ? theme.accent : theme.text }]}>{o.label}</Text>
                  {on && <Text style={[styles.text, { color: theme.accent }]}>✓</Text>}
                </Pressable>
              );
            })}
            {shown.length === 0 && <Text style={[styles.text, { color: theme.muted }]}>{t("nothing")}</Text>}
          </ScrollView>
        </>
      )}
    </Sheet>
  );
}

/** A day, as `YYYY-MM-DD`, chosen in its month. */
export function PickDate({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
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
    <Sheet label={label} value={value && say(value)}>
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
        </>
      )}
    </Sheet>
  );
}

/** What is chosen, and the sheet it opens. */
function Sheet({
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
      <Modal visible={open} transparent animationType="slide" onRequestClose={close}>
        <Pressable accessible={false} style={styles.shade} onPress={close} />
        <SafeAreaView edges={["bottom"]} style={[styles.sheet, { backgroundColor: theme.surface }]}>
          <View style={styles.months}>
            <Text
              accessibilityRole="header"
              style={[styles.text, styles.strong, styles.grow, { color: theme.text }]}
            >
              {label}
            </Text>
            <Button kind="plain" label={t(done ? "done" : "close")} onPress={close} />
          </View>
          {children(close)}
        </SafeAreaView>
      </Modal>
    </>
  );
}

const styles = StyleSheet.create({
  text: { fontSize: 16, lineHeight: 22 },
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
  shade: { flex: 1, backgroundColor: "#0006" },
  sheet: { borderTopLeftRadius: 18, borderTopRightRadius: 18, padding: 16, gap: 10, maxHeight: "75%" },
  search: { minHeight: 44, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 16 },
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
