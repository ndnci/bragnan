/** One conversation of a shared space (ADR-0271): what everybody asked and was answered, and the box to go on with it. */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { ActivityIndicator, Alert, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { SafeAreaView } from "react-native-safe-area-context";
import { useFormatter, useTranslations } from "use-intl";
import { approvalBatches, isTerminal } from "@bragnan/client";
import { stagesOf } from "@bragnan/client/stages";
import { subjectOf } from "@bragnan/client/tools";
import { useAnswer } from "@/answer";
import { useInFront, useSeen } from "@/board";
import {
  useDeleteThread,
  useMarkThread,
  useRenameThread,
  useSpaces,
  useThread,
  type Said,
  type SpaceThread,
} from "@/spaces";
import { AnswerValues } from "@/ui/answer/context";
import { MenuSheet } from "@/ui/AnswerMenu";
import { ApprovalCard } from "@/ui/ApprovalCard";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { AboveKeyboard, Actions, Button, Field, IconButton, Note, Notice, Screen } from "@/ui/kit";
import { Markdown } from "@/ui/Markdown";
import { RunHeld, RunNow } from "@/ui/run/RunNow";
import { RunSteps } from "@/ui/run/RunSteps";
import { SkeletonRows } from "@/ui/Skeleton";
import { WriteInSpace } from "@/ui/spaces/WriteInSpace";
import { mix, useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

/** How far from its end a conversation still shows its last message, in points. */
const NEAR_END = 80;
const OVER = ["succeeded", "failed", "cancelled"];
const nothing = () => undefined;

export default function ThreadScreen() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("shared.spaces");
  const theme = useTheme();
  const failure = useFailure();
  const inFront = useInFront();
  const spaces = useSpaces();
  const read = useThread(id);
  const { mutate: mark } = useMarkThread(id);
  const [naming, setNaming] = useState(false);
  useSeen("thread", id);
  const page = useRef<ComponentRef<typeof ScrollView>>(null);
  /** The last message is in view: it stays there when the keyboard takes its place. */
  const atEnd = useRef(true);
  /** What was said before is being read: the end is not brought back under the eyes. */
  const older = useRef(false);

  const thread = read.data?.pages[0]?.thread;
  const said = [...(read.data?.pages ?? [])].reverse().flatMap((p) => p.said);
  const space = spaces?.find((w) => w.id === thread?.workspace_id);
  const unread = thread?.unread ?? false;
  useEffect(() => {
    if (inFront && unread) mark({ seen: true });
  }, [inFront, unread, mark, said.length]);

  if (!thread || !space)
    return (
      <Screen>
        <Stack.Screen options={{ title: "" }} />
        {read.isError ? <Notice tone="danger">{failure(read.error)}</Notice> : <SkeletonRows />}
      </Screen>
    );
  if (naming) return <Name thread={thread} onClose={() => setNaming(false)} />;
  const own = said.findLast((s) => s.mine && !OVER.includes(s.status));
  return (
    <SafeAreaView edges={["bottom"]} style={[styles.whole, { backgroundColor: theme.bg }]}>
      <Stack.Screen
        options={{
          title: thread.title,
          headerRight: () => <Menu thread={thread} onName={() => setNaming(true)} />,
        }}
      />
      <AboveKeyboard>
        <ScrollView
          ref={page}
          style={styles.whole}
          contentContainerStyle={styles.body}
          keyboardShouldPersistTaps="handled"
          scrollEventThrottle={100}
          onScroll={({ nativeEvent: { contentOffset, contentSize, layoutMeasurement } }) => {
            atEnd.current = contentOffset.y + layoutMeasurement.height > contentSize.height - NEAR_END;
          }}
          onLayout={() => {
            if (atEnd.current) page.current?.scrollToEnd({ animated: false });
          }}
          onContentSizeChange={() => {
            if (older.current) older.current = false;
            else page.current?.scrollToEnd({ animated: false });
          }}
        >
          {read.hasNextPage && (
            <Button
              kind="plain"
              label={t("older")}
              busy={read.isFetchingNextPage}
              onPress={() => {
                older.current = true;
                void read.fetchNextPage();
              }}
            />
          )}
          {said.map((s) => (
            <Exchange key={s.run_id} said={s} />
          ))}
        </ScrollView>
        <View style={styles.write}>
          {thread.writes ? (
            <WriteInSpace space={space} thread={id} working={own} />
          ) : (
            <Note>{t("onlyRead")}</Note>
          )}
        </View>
      </AboveKeyboard>
    </SafeAreaView>
  );
}

function Menu({ thread, onName }: { thread: SpaceThread; onName: () => void }) {
  const t = useTranslations("shared.spaces");
  const tr = useTranslations("shared.reading");
  const router = useRouter();
  const failure = useFailure();
  const mark = useMarkThread(thread.id);
  const remove = useDeleteThread(thread.id);
  const [open, setOpen] = useState(false);
  const failed = { onError: (e: Error) => Alert.alert(failure(e)) };
  return (
    <>
      <IconButton
        icon={thread.told ? "bell" : "bellOff"}
        label={t(thread.told ? "told.on" : "told.off")}
        chosen={thread.told}
        tone={thread.told ? "accent" : "muted"}
        busy={mark.isPending && mark.variables.told !== undefined}
        onPress={() => mark.mutate({ told: !thread.told }, failed)}
      />
      {(thread.writes || thread.deletes) && (
        <IconButton icon="more" label={tr("more")} busy={remove.isPending} onPress={() => setOpen(true)} />
      )}
      <MenuSheet
        open={open}
        title={thread.title}
        groups={[
          {
            answers: [
              ...(thread.writes
                ? [{ value: "name" as const, icon: "pencil" as const, name: t("rename") }]
                : []),
              ...(thread.deletes
                ? [{ value: "delete" as const, icon: "trash" as const, name: t("delete") }]
                : []),
            ],
          },
        ]}
        onClose={() => setOpen(false)}
        onPick={(what) => {
          setOpen(false);
          if (what === "name") return onName();
          Alert.alert(t("sure.title", { name: thread.title }), t("sure.what"), [
            { text: t("cancel"), style: "cancel" },
            {
              text: t("sure.do"),
              style: "destructive",
              onPress: () => remove.mutate(undefined, { ...failed, onSuccess: () => router.back() }),
            },
          ]);
        }}
      />
    </>
  );
}

function Name({ thread, onClose }: { thread: SpaceThread; onClose: () => void }) {
  const t = useTranslations("shared.spaces");
  const failure = useFailure();
  const rename = useRenameThread(thread.id);
  const [name, setName] = useState(thread.title);
  return (
    <Screen>
      <Stack.Screen options={{ title: t("rename"), headerRight: undefined }} />
      <Field label={t("name")} value={name} maxLength={120} autoFocus onChangeText={setName} />
      <Note>{t("nameAbout")}</Note>
      {rename.isError && <Notice tone="danger">{failure(rename.error)}</Notice>}
      <Actions>
        <Button kind="neutral" label={t("cancel")} onPress={onClose} />
        <Button
          label={t("save")}
          busy={rename.isPending}
          disabled={!name.trim()}
          onPress={() => rename.mutate(name, { onSuccess: onClose })}
        />
      </Actions>
    </Screen>
  );
}

/** What one member asked, and what they were answered. */
function Exchange({ said }: { said: Said }) {
  const t = useTranslations("shared.spaces");
  const format = useFormatter();
  const theme = useTheme();
  const { automation } = said;
  // What an automation asked is nobody's message, its owner's neither.
  const mine = said.mine && !automation;
  const who = automation ? t("automations.by", { automation, name: said.who }) : mine ? t("you") : said.who;
  return (
    <View style={styles.exchange}>
      <View style={[styles.asked, mine ? styles.mine : styles.theirs]}>
        <Text style={[styles.who, { color: theme.muted }]}>
          {`${who} · ${format.relativeTime(new Date(said.asked_at), Date.now())}`}
        </Text>
        {said.asked.trim() !== "" && (
          <View
            style={[
              styles.bubble,
              { backgroundColor: mine ? mix(theme.accent, theme.surface, 0.14) : theme.surface },
            ]}
          >
            <Text selectable style={[styles.words, { color: theme.text }]}>
              {said.asked}
            </Text>
          </View>
        )}
        {said.files.map((name) => (
          <View key={name} style={styles.file}>
            <Icon name="attach" color={theme.muted} size={14} />
            <Text numberOfLines={1} style={[styles.who, { color: theme.muted }]}>
              {name}
            </Text>
          </View>
        ))}
      </View>
      {said.answer ? (
        <AnswerValues id={said.run_id} ask={nothing} asking={false} written over>
          <Markdown source={said.answer} writing={false} />
        </AnswerValues>
      ) : mine && !OVER.includes(said.status) ? (
        <AtWork id={said.run_id} />
      ) : (
        <State said={said} />
      )}
    </View>
  );
}

/** Where a request without an answer is, for who did not ask it. */
function State({ said }: { said: Said }) {
  const t = useTranslations("shared.spaces.state");
  const theme = useTheme();
  if (OVER.includes(said.status))
    return <Note>{t(said.status === "cancelled" ? "cancelled" : "failed")}</Note>;
  const waits = said.status === "waiting_user" || said.status === "paused";
  return (
    <View style={styles.file}>
      {!waits && <ActivityIndicator size="small" color={theme.muted} />}
      <Note>{t(waits ? "waits" : "works", { name: said.who })}</Note>
    </View>
  );
}

/** The person's own request, followed step by step until its answer is read with the others. */
function AtWork({ id }: { id: string }) {
  const failure = useFailure();
  const view = useAnswer(id);
  const [failed, setFailed] = useState<string | null>(null);
  if (!view) return <SkeletonRows />;
  const stages = stagesOf(view, subjectOf);
  return (
    <>
      {!isTerminal(view.phase) && (
        <RunNow
          runId={id}
          view={view}
          stages={stages}
          stopping={false}
          onError={(e) => setFailed(failure(e))}
        />
      )}
      {failed && <Notice tone="danger">{failed}</Notice>}
      <RunHeld runId={id} view={view} />
      <RunSteps runId={id} stages={stages} steps={view.steps} />
      {approvalBatches(view.approvals).map((asked) => (
        <ApprovalCard key={asked[0].id} asked={asked} />
      ))}
      {view.text !== "" && (
        <AnswerValues id={id} ask={nothing} asking={false} written={isTerminal(view.phase)}>
          <Markdown source={view.text} writing={!isTerminal(view.phase)} />
        </AnswerValues>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  whole: { flex: 1 },
  body: { padding: 16, gap: 26 },
  write: { paddingHorizontal: 12, paddingBottom: 8 },
  exchange: { gap: 10 },
  asked: { maxWidth: "88%", gap: 4 },
  mine: { alignSelf: "flex-end", alignItems: "flex-end" },
  theirs: { alignSelf: "flex-start", alignItems: "flex-start" },
  bubble: { borderRadius: 18, paddingHorizontal: 14, paddingVertical: 9 },
  words: { fontSize: 16, lineHeight: 22 },
  who: { fontSize: 13 },
  file: { flexDirection: "row", alignItems: "center", gap: 6 },
});
