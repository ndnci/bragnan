/** Tables (ADR-0182): the person's lists with the columns they chose. */
import { RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Note, Notice, Row } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function Tables() {
  const t = useTranslations("shared.tables");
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
        <Row
          key={x.id}
          accessibilityLabel={`${x.name}, ${t("rows", { count: x.rows })}`}
          onPress={() => router.push({ pathname: "/table/[id]", params: { id: x.id } })}
        >
          <Icon name="table" color={theme.accent} />
          <View style={styles.said}>
            <Text style={[styles.name, { color: theme.text }]} numberOfLines={1}>
              {x.name}
            </Text>
            <Note>{t("rows", { count: x.rows })}</Note>
          </View>
        </Row>
      ))}
      {tables.data && <Note>{t("wider")}</Note>}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 8 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 17 },
});
