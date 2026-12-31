/**
 * A text file edited on the phone (ADR-0110): its text, saved as a new version. Colours, Markdown
 * beside its result and the versions are on the web.
 */
import { useState } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams, usePreventRemove } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { editKind, savedText, type Opened } from "@bragnan/client/edit";
import { ApiError, unwrap } from "@bragnan/sdk";
import { readText, saveText } from "@/native";
import { useSeen } from "@/board";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { MONO } from "@/ui/fonts";
import { AboveKeyboard, Button, Notice } from "@/ui/kit";
import { SkeletonText } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { TextInput } from "@/ui/Text";

export default function FileScreen() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("files");
  const tc = useTranslations("common");
  const api = useApi();
  const { instance, session } = useApp();
  useSeen("file", id);
  const opened = useQuery({
    // What is on the screen is being changed: it is never replaced under the person's fingers, nor read again with the
    // other things of the file when one of them changes ("file", board.ts).
    queryKey: ["file-text", instance?.id, id],
    staleTime: Infinity,
    gcTime: 0,
    enabled: !!session,
    queryFn: async () => {
      const file = await unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id } } }));
      return { file, content: await readText(session!, id, file.current_version) };
    },
  });
  const file = opened.data?.file;
  const content = opened.data?.content;
  return (
    <>
      <Stack.Screen options={{ title: file?.name ?? "" }} />
      {file && content ? (
        <Editor
          key={file.current_version}
          id={id}
          name={file.name}
          mime={file.mime}
          version={file.current_version}
          content={content}
          onReload={() => void opened.refetch()}
        />
      ) : (
        <View style={styles.body}>
          {opened.isError ? (
            <Notice tone="danger">{tc("error")}</Notice>
          ) : content === null ? (
            <Notice tone="warn">{t("notUtf8")}</Notice>
          ) : (
            <SkeletonText />
          )}
        </View>
      )}
    </>
  );
}

function Editor({
  id,
  name,
  mime,
  version,
  content,
  onReload,
}: {
  id: string;
  name: string;
  mime: string;
  version: number;
  content: Opened;
  onReload: () => void;
}) {
  const t = useTranslations("files");
  const tc = useTranslations("common");
  const failure = useFailure();
  const theme = useTheme();
  const api = useApi();
  const qc = useQueryClient();
  const { session } = useApp();
  const { bottom } = useSafeAreaInsets();
  const [text, setText] = useState(content.text);
  const [saved, setSaved] = useState(content.text);
  const [base, setBase] = useState(version);
  const [leaving, setLeaving] = useState(false);
  const [note, setNote] = useState<{ text: string; tone: "danger" | "ok" }>();
  const dirty = text !== saved;
  const code = editKind(name, mime).kind === "code";

  usePreventRemove(dirty && !leaving, ({ repeat }) =>
    Alert.alert(t("leaveTitle"), t("leaveBody"), [
      { text: tc("cancel"), style: "cancel" },
      {
        text: t("leave"),
        style: "destructive",
        onPress: () => {
          setLeaving(true);
          repeat();
        },
      },
    ]),
  );

  const save = useMutation({
    mutationFn: (over: number) =>
      saveText(session!, { id, name, base: over }, savedText({ ...content, text })),
    onSuccess: (now) => {
      setSaved(text);
      setBase(now.current_version);
      setNote({ text: t("saved", { version: now.current_version }), tone: "ok" });
      void qc.invalidateQueries({ queryKey: ["files"] });
    },
    onError: (e) => {
      if (e instanceof ApiError && e.fields.some((f) => f.code === "changed")) askWhich();
      else setNote({ text: failure(e), tone: "danger" });
    },
  });
  const askWhich = () =>
    Alert.alert(t("changedTitle"), t("changedBody"), [
      { text: tc("cancel"), style: "cancel" },
      {
        text: t("takeTheirs"),
        style: "destructive",
        onPress: () => {
          setText(saved);
          onReload();
        },
      },
      {
        text: t("saveMine"),
        onPress: () =>
          void unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id } } })).then(
            (now) => save.mutate(now.current_version),
            () => setNote({ text: tc("error"), tone: "danger" }),
          ),
      },
    ]);

  return (
    <AboveKeyboard>
      <TextInput
        multiline
        accessibilityLabel={t("textOf", { name })}
        value={text}
        onChangeText={(now) => {
          setText(now);
          setNote(undefined);
        }}
        autoCapitalize={code ? "none" : "sentences"}
        autoCorrect={!code}
        spellCheck={!code}
        textAlignVertical="top"
        style={[
          styles.text,
          { color: theme.text, backgroundColor: theme.surface },
          code && { fontFamily: MONO, fontSize: 14 },
        ]}
      />
      <View style={[styles.bar, { borderColor: theme.line, paddingBottom: 12 + bottom }]}>
        <View style={styles.fill}>{note && <Notice tone={note.tone}>{note.text}</Notice>}</View>
        <Button
          label={tc("save")}
          busy={save.isPending}
          disabled={!dirty}
          onPress={() => save.mutate(base)}
        />
      </View>
    </AboveKeyboard>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  body: { padding: 16 },
  text: { flex: 1, padding: 16, fontSize: 16, lineHeight: 23 },
  bar: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    padding: 12,
    borderTopWidth: StyleSheet.hairlineWidth,
  },
});
