/** The pictures taken on this day of earlier years (ADR-0304), the last year first: the same as on the web. */
import { StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { localDay } from "@bragnan/client/health";
import { yearsOf } from "@bragnan/client/memories";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Note } from "../kit";
import { Grid } from "../pictures";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { Failed } from "./parts";
import { useTick } from "./small";
import { TileSkeleton } from "./Waiting";

export function MemoriesTile() {
  const t = useTranslations("shared.pages.memories");
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const day = localDay(new Date(useTick(60_000)));
  const found = useQuery({
    queryKey: ["files", instance?.id, "on-this-day", day],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/files/on-this-day", { params: { query: { day } } })),
  });
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="memories" />;
  const { pictures, around } = found.data;
  if (pictures.length === 0) return <Note>{t("none")}</Note>;
  return (
    <View style={styles.all}>
      {around && <Note>{t("around")}</Note>}
      {yearsOf(pictures, day).map(({ year, ago, files }) => (
        <View key={year} style={styles.year}>
          <View accessible accessibilityRole="header" style={styles.head}>
            <Text style={[styles.ago, { color: theme.text }]}>{t("ago", { years: ago })}</Text>
            <Note>{year}</Note>
          </View>
          <Grid pictures={files.map((file) => ({ file }))} />
        </View>
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 16 },
  year: { gap: 6 },
  head: { flexDirection: "row", alignItems: "baseline", gap: 8 },
  ago: { fontSize: 15, lineHeight: 21, fontWeight: "500" },
});
