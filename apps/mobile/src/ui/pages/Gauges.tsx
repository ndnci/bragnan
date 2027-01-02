/** Numbers drawn against what they should reach, as on the web: half a ring that fills up. */
import { StyleSheet, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { useFormatter, useTranslations } from "use-intl";
import { GAUGE, GAUGE_LENGTH, GAUGE_PATH, gaugeLook, type Gauge } from "@bragnan/client/gauge";
import type { TileConfig } from "@bragnan/client/pages";
import type { Worth } from "@bragnan/client/values";
import type { Page } from "@/pages";
import { Field, Label, Note, Notice, Toggle } from "../kit";
import { mix, useTheme } from "../theme";
import { numberOf } from "../tables/values";
import { Text } from "../Text";
import { usePageData, useWriteValue } from "./data";
import { FollowField } from "./FollowFields";
import { useState } from "react";

export function GaugeOf({ gauge, value, label }: { gauge: Gauge; value: Worth; label?: string }) {
  const t = useTranslations("shared.pages.data");
  const theme = useTheme();
  const format = useFormatter();
  const write = useWriteValue();
  const { values } = usePageData();
  const look = gaugeLook(gauge, values);
  if (!look) return <Notice>{t("gaugeWaits")}</Notice>;
  const share = format.number(look.reached, { style: "percent", maximumFractionDigits: 0 });
  const of = t("gaugeOf", { share, most: write({ ...value, value: look.most }) ?? "" });
  const said = write(value) ?? "–";
  return (
    <View accessible accessibilityLabel={`${label ?? value.name}: ${said}. ${of}`} style={styles.all}>
      {label && (
        <View style={styles.label}>
          <Note>{label}</Note>
        </View>
      )}
      <View style={styles.ring}>
        <Svg width="100%" height="100%" viewBox={`0 0 ${GAUGE.width} ${GAUGE.height}`}>
          <Path
            d={GAUGE_PATH}
            fill="none"
            stroke={mix(theme.accent, theme.surface, 0.16)}
            strokeWidth={GAUGE.stroke}
            strokeLinecap="round"
          />
          {look.full > 0 && (
            <Path
              d={GAUGE_PATH}
              fill="none"
              stroke={theme.accent}
              strokeWidth={GAUGE.stroke}
              strokeLinecap="round"
              strokeDasharray={[look.full * GAUGE_LENGTH, GAUGE_LENGTH * 2]}
            />
          )}
        </Svg>
        <Text numberOfLines={1} adjustsFontSizeToFit style={[styles.worth, { color: theme.text }]}>
          {said}
        </Text>
      </View>
      <Note>{of}</Note>
    </View>
  );
}

/** Which of the numbers shown are drawn as a gauge, and what each should reach. */
export function GaugeFields({
  page,
  config,
  onChange,
}: {
  page: Page;
  config: TileConfig;
  onChange: (gauges: Gauge[] | undefined) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const { values } = usePageData();
  const gauges = (config.gauges ?? []).filter((g) => config.values?.includes(g.value));
  const put = (name: string, gauge: Gauge | null) => {
    const others = gauges.filter((g) => g.value !== name);
    const all = gauge ? [...others, gauge] : others;
    onChange(all.length > 0 ? all : undefined);
  };
  const numbers = (config.values ?? []).flatMap(
    (name) => values.find((v) => v.name === name && v.kind === "number") ?? [],
  );
  return numbers.map((v) => {
    const gauge = gauges.find((g) => g.value === v.name);
    const most = v.shape.max ?? undefined;
    return (
      <View key={v.name} style={styles.field}>
        <View style={styles.line}>
          <View style={styles.grow}>
            <Label>{t("gauge", { name: v.label })}</Label>
          </View>
          <Toggle
            label={t("gauge", { name: v.label })}
            value={!!gauge}
            onChange={(on) => put(v.name, on ? { value: v.name, most } : null)}
          />
        </View>
        <Note>{t("gaugeAbout")}</Note>
        {gauge && (
          <>
            <FollowField
              page={page}
              kind="number"
              name={gauge.most_value}
              onChange={(most_value) =>
                put(v.name, {
                  value: v.name,
                  least: gauge.least,
                  ...(most_value !== undefined ? { most_value } : { most }),
                })
              }
            >
              <NumberOf
                label={t("gaugeMost")}
                value={gauge.most}
                onChange={(n) => put(v.name, { ...gauge, most: n })}
              />
            </FollowField>
            <NumberOf
              label={t("gaugeLeast")}
              value={gauge.least}
              onChange={(n) => put(v.name, { ...gauge, least: n })}
            />
          </>
        )}
      </View>
    );
  });
}

function NumberOf({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number | undefined;
  onChange: (n: number | undefined) => void;
}) {
  const [text, setText] = useState(value === undefined ? "" : String(value));
  return (
    <Field
      label={label}
      placeholder="0"
      value={text}
      keyboardType="numbers-and-punctuation"
      onChangeText={(said) => {
        setText(said);
        onChange(numberOf(said) ?? undefined);
      }}
    />
  );
}

const styles = StyleSheet.create({
  all: { alignItems: "center", gap: 2 },
  label: { alignSelf: "stretch" },
  ring: { width: 190, maxWidth: "100%", aspectRatio: GAUGE.width / GAUGE.height, justifyContent: "flex-end" },
  worth: {
    position: "absolute",
    bottom: 0,
    left: "14%",
    right: "14%",
    fontSize: 19,
    lineHeight: 26,
    fontWeight: "700",
    textAlign: "center",
  },
  field: { gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 10 },
  grow: { flex: 1 },
});
