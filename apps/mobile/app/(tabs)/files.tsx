/** The person's files: browse folders, open a file in another app, upload one from the phone. */
import { useState } from "react";
import { Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { useRouter } from "expo-router";
import { isEditable, MAX_EDIT_BYTES } from "@bragnan/client/edit";
import { inUnit } from "@bragnan/client/measure";
import { unwrap } from "@bragnan/sdk";
import { forget, pickFiles, uploadFile } from "@/attach";
import { openFile } from "@/native";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Button, Note, Notice, Row } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

interface Place {
  id: string | null;
  name: string;
}

export default function Files() {
  const t = useTranslations("files");
  const tc = useTranslations("common");
  const failure = useFailure();
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance, session } = useApp();
  const qc = useQueryClient();
  const router = useRouter();
  const [trail, setTrail] = useState<Place[]>([]);
  const [note, setNote] = useState<{ text: string; tone: "danger" | "ok" }>();
  const here = trail.at(-1)?.id ?? null;
  const listing = useQuery({
    queryKey: ["files", instance?.id, here],
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: { folder_id: here } } })),
  });
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const commented = me.data?.features?.includes("linked_notes") ?? false;
  const refresh = () => void qc.invalidateQueries({ queryKey: ["files"] });
  const send = useMutation({
    mutationFn: async () => {
      const files = session ? await pickFiles() : [];
      try {
        for (const file of files) await uploadFile(session!, file, { folder: here });
      } finally {
        forget(files);
      }
      return files.map((f) => f.name).join(", ");
    },
    onSuccess: (name) => {
      if (name) setNote({ text: t("uploaded", { name }), tone: "ok" });
    },
    onSettled: refresh,
    onError: (e) => setNote({ text: failure(e), tone: "danger" }),
  });
  const open = useMutation({
    mutationFn: (f: { id: string; name: string }) =>
      session ? openFile(session, f.id, f.name) : Promise.resolve(),
    onError: (e) => setNote({ text: failure(e), tone: "danger" }),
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
        {/* At the root, the title of the screen says it already. */}
        <Text style={[styles.path, { color: theme.text }]} numberOfLines={1} accessibilityRole="header">
          {trail.length > 0 && [t("root"), ...trail.map((p) => p.name)].join(" / ")}
        </Text>
        <Button label={t("upload")} busy={send.isPending} onPress={() => send.mutate()} />
      </View>
      {note && <Notice tone={note.tone}>{note.text}</Notice>}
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
          <Icon name="files" color={theme.accent} />
          <Text style={[styles.name, styles.grow, { color: theme.text }]} numberOfLines={1}>
            {f.name}
          </Text>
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
                <Icon name="file" color={theme.muted} />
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
            {commented && f.scan_status !== "infected" && (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={t("notesNamed", { name: f.name })}
                onPress={() => router.push({ pathname: "/file/notes/[id]", params: { id: f.id } })}
                style={styles.notes}
              >
                <Icon name="message" color={theme.accent} size={20} />
              </Pressable>
            )}
            {f.can_edit && f.scan_status !== "infected" && isEditable(f.mime) && f.size <= MAX_EDIT_BYTES && (
              <Button
                small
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
      {listing.isLoading && <SkeletonRows />}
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
  notes: { width: 44, height: 44, alignItems: "center", justifyContent: "center" },
});
