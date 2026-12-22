/** The person's files: browse folders, open a file in another app, upload one from the phone. */
import { useState } from "react";
import { RefreshControl, ScrollView, StyleSheet, Text, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { useRouter } from "expo-router";
import { refusedByRole } from "@bragnan/client";
import { isEditable, MAX_EDIT_BYTES } from "@bragnan/client/edit";
import { inUnit } from "@bragnan/client/measure";
import { unwrap } from "@bragnan/sdk";
import { openFile, upload } from "@/native";
import { useApi, useApp } from "@/state";
import { Button, Note, Row } from "@/ui/kit";
import { useTheme } from "@/ui/theme";

interface Place {
  id: string | null;
  name: string;
}

export default function Files() {
  const t = useTranslations("files");
  const tc = useTranslations("common");
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance, session } = useApp();
  const qc = useQueryClient();
  const router = useRouter();
  const [trail, setTrail] = useState<Place[]>([]);
  const [note, setNote] = useState<{ text: string; tone?: "danger" | "ok" }>();
  const here = trail.at(-1)?.id ?? null;
  const listing = useQuery({
    queryKey: ["files", instance?.id, here],
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: { folder_id: here } } })),
  });
  const refresh = () => void qc.invalidateQueries({ queryKey: ["files"] });
  const send = useMutation({
    mutationFn: () => (session ? upload(session, here) : Promise.resolve(null)),
    onSuccess: (name) => {
      if (!name) return;
      setNote({ text: t("uploaded", { name }), tone: "ok" });
      refresh();
    },
    onError: (e) => setNote({ text: tc(refusedByRole(e) ? "role" : "error"), tone: "danger" }),
  });
  const open = useMutation({
    mutationFn: (f: { id: string; name: string }) =>
      session ? openFile(session, f.id, f.name) : Promise.resolve(),
    onError: (e) => setNote({ text: tc(refusedByRole(e) ? "role" : "error"), tone: "danger" }),
  });
  const folders = listing.data?.folders ?? [];
  const files = listing.data?.files ?? [];

  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      refreshControl={<RefreshControl refreshing={listing.isFetching} onRefresh={refresh} />}
    >
      <View style={styles.bar}>
        <Text style={[styles.path, { color: theme.text }]} numberOfLines={1} accessibilityRole="header">
          {[t("root"), ...trail.map((p) => p.name)].join(" / ")}
        </Text>
        <Button label={t("upload")} busy={send.isPending} onPress={() => send.mutate()} />
      </View>
      {note && <Note tone={note.tone}>{note.text}</Note>}
      {trail.length > 0 && (
        <Row onPress={() => setTrail((p) => p.slice(0, -1))} accessibilityLabel={tc("back")}>
          <Text style={[styles.name, { color: theme.accent }]}>← {tc("back")}</Text>
        </Row>
      )}
      {folders.map((f) => (
        <Row
          key={f.id}
          onPress={() => setTrail((p) => [...p, { id: f.id, name: f.name }])}
          accessibilityLabel={f.name}
        >
          <Text style={[styles.name, { color: theme.text }]}>📁 {f.name}</Text>
        </Row>
      ))}
      {files.map((f) => {
        const size = inUnit(f.size);
        return (
          <View key={f.id} style={styles.line}>
            <View style={styles.grow}>
              <Row
                onPress={() => open.mutate({ id: f.id, name: f.name })}
                accessibilityLabel={t("open", { name: f.name })}
              >
                <View style={styles.grow}>
                  <Text style={[styles.name, { color: theme.text }]} numberOfLines={1}>
                    {f.name}
                  </Text>
                  <Note>
                    {t("size", {
                      size: format.number(size.value, {
                        style: "unit",
                        unit: size.unit,
                        maximumFractionDigits: 1,
                      }),
                      date: format.dateTime(new Date(f.updated_at), { dateStyle: "medium" }),
                    })}
                  </Note>
                </View>
              </Row>
            </View>
            {f.can_edit && f.scan_status !== "infected" && isEditable(f.mime) && f.size <= MAX_EDIT_BYTES && (
              <Button
                kind="plain"
                label={t("edit")}
                accessibilityLabel={t("editNamed", { name: f.name })}
                onPress={() => router.push({ pathname: "/file/[id]", params: { id: f.id } })}
              />
            )}
          </View>
        );
      })}
      {!listing.isLoading && folders.length + files.length === 0 && <Note>{t("empty")}</Note>}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 4 },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  bar: { flexDirection: "row", alignItems: "center", gap: 12, marginBottom: 8 },
  path: { flex: 1, fontSize: 17, fontWeight: "600" },
  name: { fontSize: 16 },
  grow: { flex: 1 },
});
