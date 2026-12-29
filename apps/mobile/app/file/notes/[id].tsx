/** What goes with a file (ADR-0218): the notes it names and those that name it, and its comments, read and written. */
import { useState } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { discussions, isNote, MAX_COMMENT, noteName } from "@bragnan/client/notes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useSeen } from "@/board";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import {
  Actions,
  Badge,
  Button,
  Card,
  Field,
  IconButton,
  Label,
  Note,
  Notice,
  Row,
  Screen,
  Title,
} from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

type Comment = Schemas["FileComment"];

export default function FileNotes() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const tl = useTranslations("shared.fileNotes.linked");
  const t = useTranslations("shared.fileNotes.comments");
  const tc = useTranslations("common");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const failure = useFailure();
  const { instance } = useApp();
  useSeen("file", id);
  const path = { params: { path: { id } } };
  const file = useQuery({
    queryKey: ["file", instance?.id, id, "entry"],
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", path)),
  });
  const note = file.data ? isNote(file.data.mime) : false;
  const links = useQuery({
    queryKey: ["file", instance?.id, id, "links"],
    enabled: note,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/notes", path)),
  });
  const comments = useQuery({
    queryKey: ["file", instance?.id, id, "comments"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/comments", path)),
  });
  const [settledToo, setSettledToo] = useState(false);
  const { open, settled } = discussions<Comment>(comments.data ?? []);
  const wrong = file.error ?? comments.error ?? links.error;
  const canWrite = !!file.data?.can_edit && !file.data.deleted_at;

  const linked = (n: { id: string; name: string }) => (
    <Row
      key={n.id}
      accessibilityLabel={noteName(n.name)}
      onPress={() => router.push({ pathname: "/file/notes/[id]", params: { id: n.id } })}
    >
      <Icon name="file" color={theme.muted} />
      <Text style={[styles.grow, { color: theme.text }]} numberOfLines={1}>
        {noteName(n.name)}
      </Text>
    </Row>
  );

  return (
    <Screen>
      <Stack.Screen options={{ title: file.data?.name ?? "" }} />
      {wrong && (
        <>
          <Notice tone="danger">{failure(wrong)}</Notice>
          <Button kind="plain" label={tc("retry")} onPress={() => void comments.refetch()} />
        </>
      )}
      <View style={styles.head}>
        <View style={styles.grow}>
          <Title>{t("title")}</Title>
        </View>
        {settled.length > 0 && (
          <Button
            small
            kind="neutral"
            expanded={settledToo}
            label={settledToo ? t("hideSettled") : t("showSettled", { count: settled.length })}
            onPress={() => setSettledToo((on) => !on)}
          />
        )}
      </View>
      {comments.isLoading && <SkeletonRows />}
      {comments.data && open.length === 0 && <Note>{t("empty")}</Note>}
      {[...open, ...(settledToo ? settled : [])].map(([c, answers]) => (
        <Discussion key={c.id} file={id} comment={c} answers={answers} canWrite={canWrite} />
      ))}
      {canWrite && <Writing file={id} label={t("yours")} send={t("send")} />}
      {links.data && (
        <>
          <Title>{tl("title")}</Title>
          <Label muted>{tl("from")}</Label>
          {links.data.from.length === 0 ? <Note>{tl("fromNone")}</Note> : links.data.from.map(linked)}
          <Label muted>{tl("names")}</Label>
          {links.data.names.length === 0 && <Note>{tl("namesNone")}</Note>}
          {links.data.names.map((n) =>
            n.file ? (
              linked(n.file)
            ) : (
              <Row key={n.key}>
                <View style={styles.grow}>
                  <Text style={{ color: theme.muted }}>{noteName(n.name)}</Text>
                  <Note>{tl("missing")}</Note>
                </View>
              </Row>
            ),
          )}
        </>
      )}
    </Screen>
  );
}

function useAgain(file: string) {
  const qc = useQueryClient();
  const { instance } = useApp();
  return () => qc.invalidateQueries({ queryKey: ["file", instance?.id, file, "comments"] });
}

function Writing({
  file,
  label,
  send,
  parent,
  onDone,
  onCancel,
}: {
  file: string;
  label: string;
  send: string;
  parent?: string;
  onDone?: () => void;
  onCancel?: () => void;
}) {
  const tc = useTranslations("common");
  const api = useApi();
  const failure = useFailure();
  const again = useAgain(file);
  const [body, setBody] = useState("");
  const words = body.trim();
  const add = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/v1/files/{id}/comments", {
          params: { path: { id: file } },
          body: { body: words, parent_id: parent },
        }),
      ),
    onSuccess: () => {
      setBody("");
      onDone?.();
    },
    onSettled: again,
  });
  return (
    <View style={styles.writing}>
      <Field label={label} value={body} onChangeText={setBody} multiline maxLength={MAX_COMMENT} />
      {add.error && <Notice tone="danger">{failure(add.error)}</Notice>}
      <Actions end>
        {onCancel && <Button small kind="neutral" label={tc("cancel")} onPress={onCancel} />}
        <Button small label={send} disabled={!words} busy={add.isPending} onPress={() => add.mutate()} />
      </Actions>
    </View>
  );
}

function Discussion({
  file,
  comment: c,
  answers,
  canWrite,
}: {
  file: string;
  comment: Comment;
  answers: Comment[];
  canWrite: boolean;
}) {
  const t = useTranslations("shared.fileNotes.comments");
  const ts = useTranslations("shared.fileNotes");
  const tc = useTranslations("common");
  const theme = useTheme();
  const api = useApi();
  const failure = useFailure();
  const again = useAgain(file);
  const [answering, setAnswering] = useState(false);
  const settle = useMutation({
    mutationFn: () =>
      unwrap(
        api.PATCH("/api/v1/files/comments/{id}", {
          params: { path: { id: c.id } },
          body: { resolved: !c.resolved_at },
        }),
      ),
    onSettled: again,
  });
  const remove = useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/files/comments/{id}", { params: { path: { id } } })),
    onSettled: again,
  });
  const askRemove = (id: string) =>
    Alert.alert(ts("sureTitle"), ts("sureWhat"), [
      { text: tc("cancel"), style: "cancel" },
      { text: ts("sureDo"), style: "destructive", onPress: () => remove.mutate(id) },
    ]);
  const wrong = settle.error ?? remove.error;
  return (
    <Card>
      {c.quote ? (
        <Text style={[styles.quote, { color: theme.muted, borderColor: theme.accent }]} numberOfLines={4}>
          {c.quote}
        </Text>
      ) : null}
      <Words
        comment={c}
        settled={!!c.resolved_at}
        onDelete={canWrite && c.mine ? () => askRemove(c.id) : undefined}
      />
      {answers.map((a) => (
        <View key={a.id} style={[styles.answer, { borderColor: theme.line }]}>
          <Words comment={a} onDelete={canWrite && a.mine ? () => askRemove(a.id) : undefined} />
        </View>
      ))}
      {wrong && <Notice tone="danger">{failure(wrong)}</Notice>}
      {canWrite && (
        <>
          {!answering && (
            <Actions>
              <Button small kind="neutral" label={t("answer")} onPress={() => setAnswering(true)} />
              <Button
                small
                kind="quiet"
                icon="check"
                busy={settle.isPending}
                label={c.resolved_at ? t("reopen") : t("settle")}
                onPress={() => settle.mutate()}
              />
            </Actions>
          )}
          {answering && (
            <Writing
              file={file}
              label={t("yourAnswer")}
              send={t("answer")}
              parent={c.id}
              onDone={() => setAnswering(false)}
              onCancel={() => setAnswering(false)}
            />
          )}
        </>
      )}
    </Card>
  );
}

function Words({
  comment: c,
  settled,
  onDelete,
}: {
  comment: Comment;
  settled?: boolean;
  onDelete?: () => void;
}) {
  const t = useTranslations("shared.fileNotes.comments");
  const format = useFormatter();
  const theme = useTheme();
  const said = [
    c.author ?? t("someone"),
    c.by_assistant && t("byAssistant"),
    format.relativeTime(new Date(c.created_at), new Date()),
    c.edited_at && `· ${t("edited")}`,
  ];
  return (
    <View style={styles.words}>
      <View style={styles.head}>
        <View style={styles.grow}>
          <Note>{said.filter(Boolean).join(" ")}</Note>
        </View>
        {settled && (
          <Badge tone="ok" icon="check">
            {t("settled")}
          </Badge>
        )}
        {onDelete && <IconButton icon="trash" label={t("delete")} onPress={onDelete} />}
      </View>
      <Text style={{ color: theme.text }}>{c.body}</Text>
    </View>
  );
}

const styles = StyleSheet.create({
  grow: { flex: 1 },
  writing: { gap: 8 },
  words: { gap: 4 },
  head: { flexDirection: "row", alignItems: "center", gap: 8 },
  quote: { borderStartWidth: 2, paddingStart: 10 },
  answer: { borderStartWidth: 1, paddingStart: 12 },
});
