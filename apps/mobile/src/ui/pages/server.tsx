/** The widgets for who runs the instance (ADR-0260): the same as on the web. */
import { StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { careOf } from "@bragnan/client/pages";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Note } from "../kit";
import { TileSkeleton } from "./Waiting";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { Failed, Line, styles } from "./parts";

/** Between two readings of the machine. */
const EVERY_MS = 10_000;

function useMe() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) }).data;
}

/** What the machine uses, and what the checks of Health found. */
export function ServerTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.server");
  const tu = useTranslations("shared.pages.use");
  const theme = useTheme();
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const me = useMe();
  const mine = !!me?.role.capabilities.includes("server");
  const read = useQuery({
    queryKey: ["server", instance?.id, "use"],
    enabled: mine,
    queryFn: () => unwrap(api.GET("/api/v1/admin/server/use")),
    refetchInterval: EVERY_MS,
  });
  const health = useQuery({
    queryKey: ["health-checks", instance?.id],
    enabled: mine,
    queryFn: () => unwrap(api.GET("/api/v1/health")),
  });
  if (me && !mine) return <Note>{t("notYours")}</Note>;
  if (read.isError && !read.data) return <Failed error={read.error} />;
  const now = read.data;
  if (!now) return <TileSkeleton kind="server" />;
  const size = (bytes: number) =>
    format.number(bytes / 2 ** 30, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
  const lines = [
    {
      name: tu("processor"),
      share: now.cpu_percent / 100,
      about: tu("processors", { count: now.processors }),
    },
    ...[
      { name: tu("memory"), used: now.memory_bytes, total: now.memory_total_bytes },
      { name: tu("disk"), used: now.disk_bytes, total: now.disk_total_bytes },
      ...now.gpus.map((g) => ({ name: g.name, used: g.memory_bytes, total: g.memory_total_bytes })),
    ].map(({ name, used, total }) => ({
      name,
      share: total > 0 ? used / total : 0,
      about: tu("of", { used: size(used), total: size(total) }),
    })),
  ];
  const care = health.data && careOf(health.data.checks);
  return (
    <View style={own.lines}>
      {lines.map(({ name, share, about }, i) => (
        <View key={`${name}-${i}`} style={own.line}>
          <View style={own.both}>
            <Text numberOfLines={1} style={[styles.said, styles.about, { color: theme.text }]}>
              {name} · {about}
            </Text>
            <Text style={[styles.name, styles.strong, { color: theme.text }]}>
              {format.number(share, { style: "percent", maximumFractionDigits: 0 })}
            </Text>
          </View>
          <View style={[own.bar, { backgroundColor: theme.line }]}>
            <View
              style={[
                own.bar,
                {
                  width: `${Math.min(share * 100, 100)}%`,
                  backgroundColor: share >= 0.9 ? theme.danger : share >= 0.75 ? theme.warn : tone,
                },
              ]}
            />
          </View>
        </View>
      ))}
      {care && (
        <Line
          icon={care.count > 0 ? "alert" : "checked"}
          tone={care.critical ? theme.danger : care.count > 0 ? theme.warn : tone}
          name={care.count > 0 ? t("care", { count: care.count }) : t("good")}
        />
      )}
    </View>
  );
}

/** A terminal of the server needs the whole screen of a phone: this opens it. */
export function TerminalTile() {
  const t = useTranslations("shared.pages.terminal");
  const ts = useTranslations("shared.serverTerminal");
  const router = useRouter();
  const me = useMe();
  if (!me) return <TileSkeleton kind="terminal" />;
  if (!me.role.capabilities.includes("server")) return <Note>{t("notYours")}</Note>;
  if (!me.features?.includes("server_terminal")) return <Note>{t("off")}</Note>;
  return <Button kind="light" icon="terminal" label={ts("open")} onPress={() => router.push("/terminal")} />;
}

const own = StyleSheet.create({
  lines: { gap: 12 },
  line: { gap: 5 },
  both: { flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", gap: 8 },
  bar: { height: 6, borderRadius: 3, overflow: "hidden" },
});
