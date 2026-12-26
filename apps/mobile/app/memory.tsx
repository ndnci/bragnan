/** What the assistant remembers: search it, read what it learned lately, forget an item. */
import { useState } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Button, Card, Field, Label, Note, Notice, Screen, Title } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";

interface Item {
  id: string;
  content: string;
  kind: string;
}

export default function Memory() {
  const t = useTranslations("memory");
  const tc = useTranslations("common");
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const [query, setQuery] = useState("");
  const [asked, setAsked] = useState("");
  const [note, setNote] = useState<{ text: string; tone: "danger" | "ok" }>();
  const recent = useQuery({
    queryKey: ["memory", instance?.id, "recent"],
    queryFn: () => unwrap(api.GET("/api/v1/memory/items", { params: { query: { limit: 30 } } })),
    enabled: !asked,
  });
  const found = useQuery({
    queryKey: ["memory", instance?.id, "search", asked],
    queryFn: () =>
      unwrap(api.POST("/api/v1/memory/search", { body: { query: asked, limit: 20, documents: false } })),
    enabled: !!asked,
  });
  const forget = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/memory/items/{id}", { params: { path: { id } } })),
    onSuccess: () => {
      setNote({ text: t("forgotten"), tone: "ok" });
      void qc.invalidateQueries({ queryKey: ["memory"] });
    },
    onError: (e) => setNote({ text: failure(e), tone: "danger" }),
  });
  const items: Item[] = asked
    ? (found.data?.hits ?? [])
        .filter((h) => h.kind === "memory")
        .map((h) => ({ id: h.id, content: h.content, kind: h.kind }))
    : (recent.data ?? []).map((m) => ({ id: m.id, content: m.content, kind: "memory" }));
  const busy = asked ? found.isLoading : recent.isLoading;

  const confirm = (id: string) =>
    Alert.alert(t("forgetTitle"), t("forgetBody"), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("forget"), style: "destructive", onPress: () => forget.mutate(id) },
    ]);

  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      <Field
        label={t("search")}
        value={query}
        onChangeText={(v) => {
          setQuery(v);
          if (!v.trim()) setAsked("");
        }}
        returnKeyType="search"
        onSubmitEditing={() => setAsked(query.trim())}
      />
      {!asked && <Title>{t("recent")}</Title>}
      {note && <Notice tone={note.tone}>{note.text}</Notice>}
      {!busy && items.length === 0 && <Note>{t("empty")}</Note>}
      {busy && <SkeletonRows />}
      {items.map((i) => (
        <Card key={i.id} style={styles.item}>
          <View style={styles.words}>
            <Label>{i.content}</Label>
          </View>
          <Button small kind="danger" label={t("forget")} onPress={() => confirm(i.id)} />
        </Card>
      ))}
    </Screen>
  );
}

const styles = StyleSheet.create({
  item: { flexDirection: "row", alignItems: "center" },
  words: { flex: 1 },
});
