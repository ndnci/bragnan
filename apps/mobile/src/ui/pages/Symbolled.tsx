/** The symbol before the figure of a clock, a countdown or a timer, and its choice, as on the web. */
import type { ReactNode } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { USUAL_SYMBOL, type TileKind } from "@bragnan/client/pages";
import { Icon } from "../icons";
import { Note, Toggle } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";
import { Symbol, TILE_ICONS } from "./looks";
import { styles } from "./parts";
import { SYMBOLS } from "./symbols";

function Glyph({
  kind,
  symbol,
  color,
  size,
}: {
  kind: TileKind;
  symbol: string;
  color: string;
  size: number;
}) {
  return SYMBOLS[symbol] ? (
    <Symbol name={symbol} color={color} size={size} />
  ) : (
    <Icon name={TILE_ICONS[kind]} color={color} size={size} />
  );
}

export function Symbolled({
  kind,
  symbol,
  tone,
  children,
}: {
  kind: TileKind;
  symbol?: string;
  tone: string;
  children: ReactNode;
}) {
  if (!symbol) return children;
  return (
    <View style={styles.symbolled}>
      <Glyph kind={kind} symbol={symbol} color={tone} size={36} />
      {children}
    </View>
  );
}

export function SymbolField({ kind, config, onChange }: Part & { kind: TileKind }) {
  const t = useTranslations("shared.pages");
  const theme = useTheme();
  const { symbol, ...rest } = config;
  return (
    <View style={own.field}>
      <View style={own.row}>
        <View style={own.said}>
          <Text style={[own.label, { color: theme.text }]}>{t("tile.symbol")}</Text>
          <Note>{t("tile.symbolAbout")}</Note>
        </View>
        <Toggle
          label={t("tile.symbol")}
          value={!!symbol}
          onChange={(on) => onChange(on ? { ...rest, symbol: USUAL_SYMBOL } : rest)}
        />
      </View>
      {symbol && (
        <View accessibilityRole="radiogroup" accessibilityLabel={t("tile.symbolWhich")} style={own.symbols}>
          {[USUAL_SYMBOL, ...Object.keys(SYMBOLS)].map((s) => {
            const on = s === symbol;
            return (
              <Pressable
                key={s}
                accessibilityRole="radio"
                accessibilityLabel={s === USUAL_SYMBOL ? t("tile.symbolUsual") : t(`symbols.${s}`)}
                accessibilityState={{ checked: on }}
                onPress={() => onChange({ ...rest, symbol: s })}
                style={[
                  own.symbol,
                  { borderColor: on ? theme.accent : theme.line, backgroundColor: theme.surface },
                  on && { backgroundColor: mix(theme.accent, theme.surface, 0.14) },
                ]}
              >
                <Glyph kind={kind} symbol={s} color={on ? theme.accent : theme.muted} size={22} />
              </Pressable>
            );
          })}
        </View>
      )}
    </View>
  );
}

const own = StyleSheet.create({
  field: { gap: 8 },
  row: { flexDirection: "row", alignItems: "center", gap: 12 },
  said: { flex: 1, gap: 2 },
  label: { fontSize: 14, lineHeight: 20, fontWeight: "500" },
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
