/** What an import brings and where each thing goes, a card each: its number first (the web's ImportCards). */
import { Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import type { ImportCard, ImportPlace } from "@bragnan/client/imports";
import { inUnit } from "@bragnan/client/measure";
import { Icon, type IconName } from "../icons";
import { mix, useTheme } from "../theme";
import { Text } from "@/ui/Text";

const ICONS: Record<ImportPlace, IconName> = {
  memory: "memory",
  conversations: "chat",
  people: "people",
  automations: "repeat",
  tasks: "tasks",
  vault: "key",
  skills: "spark",
  files: "files",
  behind: "close",
};

export function ImportCards({
  cards,
  done = false,
  chosen,
  onChoose,
}: {
  cards: ImportCard[];
  /** It is in Bragnan. */
  done?: boolean;
  /** Before it is imported, what comes: some of it, all of it, or nothing. Null for a card without a choice. */
  chosen?: (place: ImportPlace) => boolean | "mixed" | null;
  onChoose?: (place: ImportPlace, on: boolean) => void;
}) {
  const t = useTranslations("shared.imports.cards");
  const theme = useTheme();
  const format = useFormatter();
  const size = (bytes: number) => {
    const { value, unit } = inUnit(bytes);
    return format.number(value, { style: "unit", unit, maximumFractionDigits: 1 });
  };
  const second = ({ place, more, count }: ImportCard) =>
    [
      place === "people" && count === null && t("peopleLater"),
      more.messages ? t("messages", { count: more.messages }) : null,
      more.background ? t("background", { count: more.background }) : null,
      more.projects ? t("projects", { count: more.projects }) : null,
      more.bytes ? size(more.bytes) : null,
      t(`${done ? "there" : "goes"}.${place}`),
    ]
      .filter(Boolean)
      .join(" · ");
  return (
    <View style={styles.cards}>
      {cards.map((c) => {
        const comes = chosen?.(c.place) ?? null;
        const tone = comes === false || c.place === "behind" ? theme.muted : theme.accent;
        const name = t(`names.${c.place}`);
        const number = c.count === null ? "…" : format.number(c.count);
        const card = (
          <>
            <View style={styles.top}>
              <View style={[styles.mark, { backgroundColor: mix(tone, theme.surface, 0.14) }]}>
                <Icon name={ICONS[c.place]} color={tone} size={20} />
              </View>
              {c.short && <Icon name="alert" color={theme.warn} size={18} />}
              {comes !== null && <Tick on={comes} />}
            </View>
            <Text style={[styles.number, { color: theme.text }]}>{number}</Text>
            <Text style={[styles.name, { color: theme.text }]}>{name}</Text>
            <Text style={[styles.second, { color: theme.muted }]}>{second(c)}</Text>
          </>
        );
        const look = [
          styles.card,
          { backgroundColor: theme.surface, borderColor: theme.line },
          comes === false && styles.aside,
        ];
        const said = [name, number, c.short && t("short"), second(c)].filter(Boolean).join(", ");
        return comes === null ? (
          <View key={c.place} accessible accessibilityLabel={said} style={look}>
            {card}
          </View>
        ) : (
          <Pressable
            key={c.place}
            accessibilityRole="checkbox"
            accessibilityState={{ checked: comes }}
            accessibilityLabel={said}
            onPress={() => onChoose?.(c.place, comes !== true)}
            style={look}
          >
            {card}
          </Pressable>
        );
      })}
    </View>
  );
}

/** A box, ticked, half ticked or empty. */
export function Tick({ on }: { on: boolean | "mixed" }) {
  const theme = useTheme();
  return (
    <View
      style={[
        styles.tick,
        on ? { backgroundColor: theme.accent, borderColor: theme.accent } : { borderColor: theme.muted },
      ]}
    >
      {on === "mixed" ? (
        <View style={[styles.half, { backgroundColor: theme.accentText }]} />
      ) : (
        on && <Icon name="check" color={theme.accentText} size={16} width={2.5} />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  cards: { flexDirection: "row", flexWrap: "wrap", gap: 10 },
  card: {
    flexGrow: 1,
    flexBasis: "45%",
    borderWidth: 1,
    // Said: Android keeps the dashes of a border that stops naming its style.
    borderStyle: "solid",
    borderRadius: 16,
    padding: 12,
    gap: 2,
  },
  aside: { borderStyle: "dashed" },
  top: { flexDirection: "row", alignItems: "center", gap: 8, marginBottom: 8 },
  mark: { width: 36, height: 36, borderRadius: 11, alignItems: "center", justifyContent: "center" },
  tick: {
    marginStart: "auto",
    width: 24,
    height: 24,
    borderWidth: 1.5,
    borderRadius: 7,
    alignItems: "center",
    justifyContent: "center",
  },
  half: { width: 11, height: 2.5, borderRadius: 2 },
  number: { fontSize: 24, lineHeight: 28, fontWeight: "600", fontVariant: ["tabular-nums"] },
  name: { fontSize: 14, fontWeight: "500" },
  second: { fontSize: 12, lineHeight: 16 },
});
