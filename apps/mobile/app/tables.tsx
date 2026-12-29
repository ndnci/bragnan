/** Tables (ADR-0182): the person's lists with the columns they chose. */
import { Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Note, Notice } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { mix, useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function Tables() {
  const t = useTranslations("shared.tables");
  const format = useFormatter();
  const theme = useTheme();
  const router = useRouter();
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const tables = useQuery({
    queryKey: ["tables", instance?.id, "list"],
    queryFn: () => unwrap(api.GET("/api/v1/tables", { params: { query: { archived: false } } })),
  });
  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      refreshControl={
        <RefreshControl refreshing={tables.isRefetching} onRefresh={() => void tables.refetch()} />
      }
    >
      <Stack.Screen options={{ title: t("title") }} />
      {tables.isError && <Notice tone="danger">{failure(tables.error)}</Notice>}
      {tables.isPending && <SkeletonRows />}
      {tables.data?.length === 0 && <Note>{t("none")}</Note>}
      {tables.data?.map((x) => (
        <Pressable
          key={x.id}
          accessibilityRole="button"
          accessibilityLabel={`${x.name}, ${t("rows", { count: x.rows })}`}
          onPress={() => router.push({ pathname: "/table/[id]", params: { id: x.id } })}
          style={({ pressed }) => [
            styles.card,
            { borderColor: pressed ? theme.accent : theme.line, backgroundColor: theme.surface },
          ]}
        >
          <View style={[styles.mark, { backgroundColor: mix(theme.accent, theme.surface, 0.14) }]}>
            <Icon name="table" color={theme.accent} />
          </View>
          <View style={styles.said}>
            <Text style={[styles.name, { color: theme.text }]} numberOfLines={1}>
              {x.name}
            </Text>
            {x.description ? (
              <Text style={[styles.about, { color: theme.muted }]} numberOfLines={2}>
                {x.description}
              </Text>
            ) : null}
            <Note>
              {`${t("rows", { count: x.rows })} · ${format.relativeTime(new Date(x.updated_at), Date.now())}`}
            </Note>
          </View>
        </Pressable>
      ))}
      {tables.data && <Note>{t("wider")}</Note>}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 12 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 16, lineHeight: 22, fontWeight: "600" },
  about: { fontSize: 13, lineHeight: 18 },
  card: {
    flexDirection: "row",
    alignItems: "flex-start",
    gap: 12,
    borderWidth: 1,
    borderRadius: 16,
    padding: 14,
  },
  mark: { width: 40, height: 40, borderRadius: 12, alignItems: "center", justifyContent: "center" },
});
