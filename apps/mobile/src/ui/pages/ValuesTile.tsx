/** Data of the page, to read and to change: every widget that names it follows at once (ADR-0285). */
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { Gauge } from "@bragnan/client/gauge";
import { Note, Notice } from "../kit";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { ReadingOf } from "./ApiFields";
import { Refused, usePageData, useWriteValue } from "./data";
import { GaugeOf } from "./Gauges";
import { ValueInput } from "./ValueInput";

export function ValuesTile({
  names,
  gauges = [],
}: {
  names: readonly string[];
  /** The numbers drawn against what they should reach. */
  gauges?: readonly Gauge[];
}) {
  const t = useTranslations("shared.pages.data");
  const theme = useTheme();
  const write = useWriteValue();
  const { values, change, refused } = usePageData();
  return (
    <View style={styles.all}>
      {names.map((name) => {
        const v = values.find((x) => x.name === name);
        if (!v) return <Notice key={name}>{t("gone", { name })}</Notice>;
        const gauge = v.kind === "number" ? gauges.find((g) => g.value === name) : undefined;
        if (change && !v.source && v.access !== "see") {
          const input = (
            <ValueInput key={name} value={v} label={v.label} onChange={(worth) => change(v.id, worth)} />
          );
          return gauge ? (
            <View key={name} style={styles.one}>
              <GaugeOf gauge={gauge} value={v} />
              {input}
            </View>
          ) : (
            input
          );
        }
        const said = write(v) ?? "–";
        return (
          <View key={name} style={styles.one}>
            {gauge ? (
              <GaugeOf gauge={gauge} value={v} label={v.label} />
            ) : (
              <View accessible accessibilityLabel={`${v.label}: ${said}`} style={styles.line}>
                <View style={styles.name}>
                  <Note>{v.label}</Note>
                </View>
                <Text style={[styles.worth, { color: theme.text }]}>{said}</Text>
              </View>
            )}
            {v.problem && <Notice>{t(`problem.${v.problem}`)}</Notice>}
            {v.reading && <ReadingOf value={v} />}
          </View>
        );
      })}
      <Refused error={refused} />
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 14 },
  one: { gap: 6 },
  line: { flexDirection: "row", alignItems: "baseline", gap: 12 },
  name: { flexShrink: 1, flexGrow: 1 },
  worth: { flexShrink: 1, fontSize: 17, lineHeight: 23, fontWeight: "600", textAlign: "right" },
});
