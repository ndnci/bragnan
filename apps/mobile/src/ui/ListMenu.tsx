/**
 * The menu of a screen that has several pages (ADR-0299), as on the web on a phone: a list, then what was pressed in
 * the whole screen, with the way back to the list. Never choices side by side that slide.
 */
import { Pressable, StyleSheet, View } from "react-native";
import { usePreventRemove } from "expo-router";
import { Icon, type IconName } from "./icons";
import { useTheme } from "./theme";
import { Text } from "./Text";

export function ListMenu<T extends string>({
  label,
  pages,
  onOpen,
}: {
  /** What these are the pages of. */
  label: string;
  pages: readonly { id: T; label: string; icon: IconName }[];
  onOpen: (id: T) => void;
}) {
  const theme = useTheme();
  return (
    <View
      accessibilityLabel={label}
      style={[styles.list, { borderColor: theme.line, backgroundColor: theme.surface }]}
    >
      {pages.map(({ id, label: name, icon }, i) => (
        <Pressable
          key={id}
          accessibilityRole="button"
          accessibilityLabel={name}
          onPress={() => onOpen(id)}
          style={({ pressed }) => [
            styles.row,
            i > 0 && { borderTopWidth: 1, borderTopColor: theme.line },
            pressed && { opacity: 0.6 },
          ]}
        >
          <Icon name={icon} color={theme.accent} size={21} />
          <Text style={[styles.name, { color: theme.text }]}>{name}</Text>
          <Icon name="next" color={theme.muted} size={18} />
        </Pressable>
      ))}
    </View>
  );
}

/**
 * What opened inside a screen closes before the screen does: with the arrow at the top, the button of the phone or the
 * gesture. `null`: nothing is open. What goes to another screen goes there.
 */
export function useWayBack(back: (() => void) | null) {
  usePreventRemove(back !== null, ({ data, repeat }) =>
    data.action.type === "GO_BACK" || data.action.type === "POP" ? back?.() : repeat(),
  );
}

/** The head of a page that was opened from a `ListMenu`: the way back, and its name. Its screen calls `useWayBack` too. */
export function FromMenu({ label, name, onBack }: { label: string; name: string; onBack: () => void }) {
  const theme = useTheme();
  return (
    <View style={styles.head}>
      <Pressable accessibilityRole="button" accessibilityLabel={label} onPress={onBack} style={styles.back}>
        <Icon name="previous" color={theme.accent} size={18} />
        <Text style={[styles.to, { color: theme.accent }]}>{label}</Text>
      </Pressable>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
        {name}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  list: { borderWidth: 1, borderRadius: 18, overflow: "hidden" },
  row: {
    minHeight: 54,
    flexDirection: "row",
    alignItems: "center",
    gap: 14,
    paddingHorizontal: 16,
    paddingVertical: 12,
  },
  name: { flex: 1, fontSize: 16, lineHeight: 22 },
  head: { paddingHorizontal: 16, paddingTop: 8, gap: 2 },
  back: { minHeight: 40, flexDirection: "row", alignItems: "center", alignSelf: "flex-start", gap: 6 },
  to: { fontSize: 14.5, lineHeight: 20 },
  title: { fontSize: 20, lineHeight: 26, fontWeight: "600" },
});
