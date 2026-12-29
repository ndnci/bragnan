/** What is full, since when, and the ways out of it (ADR-0142): the web's `BlockedNote`. */
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { blockWays, type Blocked } from "@bragnan/client/blocks";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button } from "./kit";
import { Text } from "./Text";
import { useTheme } from "./theme";

/** Whether the person runs the server; the instance decides, this only chooses what is proposed. */
function useRunsServer(): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  return me.data?.role?.capabilities.includes("server") ?? false;
}

export function BlockedNote({ blocked, since }: { blocked: Blocked; since?: string | null }) {
  const t = useTranslations("shared.blocks");
  const theme = useTheme();
  const { instance } = useApp();
  const ways = blockWays(blocked, useRunsServer());
  if (!ways) return null;
  const site = instance?.url.replace(/\/$/, "");
  const room = ways.ask
    ? t("ask")
    : ways.room === null
      ? null
      : ways.room === 0
        ? t("noRoom")
        : t("room", { count: ways.room });
  return (
    <View style={[styles.note, { backgroundColor: theme.surface, borderColor: theme.line }]}>
      <Text style={[styles.text, { color: theme.text }]}>
        {t(`kinds.${ways.kind}`, { used: blocked.used ?? 0, limit: blocked.limit ?? 0 })}
        {ways.wait && since && ` ${t("wait")}`}
      </Text>
      {since && <Waited since={since} />}
      {room && <Text style={[styles.text, { color: theme.muted }]}>{room}</Text>}
      {site && ways.buttons.length > 0 && (
        <View style={styles.row}>
          {ways.buttons.map(({ way, path }) => (
            <Button
              key={way}
              small
              kind="light"
              label={way === "raise" ? t("raise") : t(`buttons.${ways.kind}`)}
              onPress={() => void Linking.openURL(`${site}${path}`).catch(() => undefined)}
            />
          ))}
        </View>
      )}
    </View>
  );
}

/** The time it has waited, second after second. */
function Waited({ since }: { since: string }) {
  const t = useTranslations("shared.blocks");
  const format = useFormatter();
  const theme = useTheme();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const every = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(every);
  }, []);
  const seconds = Math.max(0, Math.round((now - Date.parse(since)) / 1000));
  const [value, unit] =
    seconds < 60 ? [seconds, "second" as const] : [Math.floor(seconds / 60), "minute" as const];
  return (
    <Text style={[styles.text, { color: theme.muted, fontVariant: ["tabular-nums"] }]}>
      {t("waited", { time: format.number(value, { style: "unit", unit, unitDisplay: "short" }) })}
    </Text>
  );
}

const styles = StyleSheet.create({
  note: { gap: 6, borderWidth: 1, borderRadius: 14, paddingHorizontal: 14, paddingVertical: 10 },
  text: { fontSize: 13.5, lineHeight: 19, textAlign: "left" },
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 2 },
});
