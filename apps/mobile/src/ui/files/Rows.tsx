/** The lines of a list of files, in Files and where a file is chosen: a folder, a file, the way there and the search. */
import type { ReactNode } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { inUnit } from "@bragnan/client/measure";
import type { Schemas } from "@bragnan/sdk";
import { FileMark } from "../FileMark";
import { Icon } from "../icons";
import { Badge, Note } from "../kit";
import { Text, TextInput } from "../Text";
import { useTheme } from "../theme";

type Entry = Schemas["FileEntry"];
type Folder = Schemas["Folder"];

const byAssistant = (f: Entry) =>
  ["agent", "created"].includes((f.provenance as { source?: string } | null)?.source ?? "");

export function SearchFiles({ value, onChange }: { value: string; onChange: (words: string) => void }) {
  const ts = useTranslations("shared.files");
  const theme = useTheme();
  return (
    <View style={[styles.search, { borderColor: theme.line, backgroundColor: theme.surface }]}>
      <Icon name="search" color={theme.muted} size={18} />
      <TextInput
        value={value}
        onChangeText={onChange}
        placeholder={ts("search")}
        accessibilityLabel={ts("search")}
        placeholderTextColor={theme.muted}
        returnKeyType="search"
        style={[styles.words, { color: theme.text }]}
      />
    </View>
  );
}

/** From the root to the folder that is open. */
export function FolderPath({ path, onOpen }: { path: Folder[]; onOpen: (folder: string | null) => void }) {
  const ts = useTranslations("shared.files");
  const root = useTranslations("files")("root");
  const theme = useTheme();
  return (
    <View accessibilityLabel={ts("path")} style={styles.path}>
      {[{ id: null, name: root }, ...path].map((p, i) => {
        const last = i === path.length;
        return (
          <View key={p.id} style={styles.crumb}>
            {i > 0 && <Text style={{ color: theme.muted }}>›</Text>}
            <Pressable
              accessibilityRole="button"
              accessibilityState={{ selected: last }}
              disabled={last}
              hitSlop={10}
              onPress={() => onOpen(p.id)}
              style={styles.step}
            >
              <Text numberOfLines={1} style={[styles.place, { color: last ? theme.text : theme.accent }]}>
                {p.name}
              </Text>
            </Pressable>
          </View>
        );
      })}
    </View>
  );
}

export function FolderRow({
  folder: f,
  off = false,
  onPress,
  children,
}: {
  folder: Folder;
  off?: boolean;
  onPress: () => void;
  /** At the end of the line: what can be done with it. */
  children?: ReactNode;
}) {
  const theme = useTheme();
  return (
    <View style={[styles.line, { borderColor: theme.line, backgroundColor: theme.surface }]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={f.name}
        disabled={off}
        onPress={onPress}
        style={styles.opens}
      >
        <Icon name="files" color={theme.accent} />
        <Text style={[styles.name, styles.grow, { color: theme.text }]} numberOfLines={1}>
          {f.name}
        </Text>
        {f.favorite && <Icon name="star" color={theme.warn} size={16} />}
      </Pressable>
      {children}
    </View>
  );
}

export function FileRow({
  file: f,
  label,
  busy = false,
  chosen,
  off,
  onPress,
  children,
}: {
  file: Entry;
  /** What a press does, for a screen reader; its name otherwise. */
  label?: string;
  busy?: boolean;
  /** Whether it is one of those chosen, where several are. */
  chosen?: boolean;
  /** Why it cannot be pressed, or only that it cannot. */
  off?: boolean | string;
  onPress: () => void;
  children?: ReactNode;
}) {
  const t = useTranslations("files");
  const ts = useTranslations("shared.files");
  const format = useFormatter();
  const theme = useTheme();
  const size = inUnit(f.size);
  return (
    <View
      style={[
        styles.line,
        { borderColor: chosen ? theme.accent : theme.line, backgroundColor: theme.surface },
        typeof off === "string" && styles.pale,
      ]}
    >
      <Pressable
        accessibilityRole={chosen === undefined ? "button" : "checkbox"}
        accessibilityLabel={label ?? f.name}
        accessibilityHint={typeof off === "string" ? off : undefined}
        accessibilityState={{ busy, disabled: !!off, ...(chosen !== undefined && { checked: chosen }) }}
        disabled={!!off}
        onPress={onPress}
        style={styles.opens}
      >
        <FileMark mime={f.mime} />
        <View style={styles.grow}>
          <Text style={[styles.name, { color: theme.text }]} numberOfLines={1}>
            {f.name}
          </Text>
          <Note>
            {f.deleted_at
              ? ts("deletedOn", { date: format.dateTime(new Date(f.deleted_at), { dateStyle: "medium" }) })
              : t("size", {
                  size: format.number(size.value, {
                    style: "unit",
                    unit: size.unit,
                    maximumFractionDigits: 1,
                  }),
                  date: format.dateTime(new Date(f.updated_at), { dateStyle: "medium" }),
                })}
          </Note>
          {(byAssistant(f) || f.scan_status === "infected" || f.scan_status === "pending") && (
            <View style={styles.marks}>
              {byAssistant(f) && <Badge tone="accent">{ts("byAgent")}</Badge>}
              {(f.scan_status === "infected" || f.scan_status === "pending") && (
                <Badge tone={f.scan_status === "infected" ? "danger" : "warn"}>
                  {ts(`scan.${f.scan_status}`)}
                </Badge>
              )}
            </View>
          )}
          {f.scan_status === "infected" && <Note>{ts("scanInfo.infected")}</Note>}
        </View>
        {f.favorite && <Icon name="star" color={theme.warn} size={16} />}
        {chosen && <Icon name="check" color={theme.accent} size={20} />}
      </Pressable>
      {children}
    </View>
  );
}

const styles = StyleSheet.create({
  line: {
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    minHeight: 52,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 14,
    paddingHorizontal: 12,
    paddingVertical: 8,
  },
  pale: { opacity: 0.45 },
  opens: { flex: 1, flexDirection: "row", alignItems: "center", gap: 10 },
  path: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", rowGap: 4 },
  crumb: { flexDirection: "row", alignItems: "center", gap: 6, maxWidth: "100%", paddingEnd: 6 },
  step: { flexShrink: 1 },
  place: { fontSize: 14, lineHeight: 20, fontWeight: "500" },
  name: { fontSize: 16, lineHeight: 22 },
  grow: { flex: 1, gap: 2 },
  marks: { flexDirection: "row", flexWrap: "wrap", gap: 6 },
  search: {
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    minHeight: 44,
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 10,
  },
  words: { flex: 1, fontSize: 16, paddingVertical: 8 },
});
