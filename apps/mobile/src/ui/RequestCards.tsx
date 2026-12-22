/**
 * The requests going on and those just finished, one card per topic (ADR-0094): a pill above the
 * composer with their points, which opens them from the bottom of the screen.
 */
import { useState } from "react";
import { Pressable, ScrollView, StyleSheet, Text, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import {
  isOver,
  progressOf,
  stateOf,
  stepOf,
  timeLeft,
  toneOf,
  type CardTone,
  type RequestCard,
} from "@bragnan/client/cards";
import type { Schemas } from "@bragnan/sdk";
import { stagesOf, type StageState } from "@bragnan/client/stages";
import { useCardsDown, useFoundRequests, usePutAway, type Opened } from "@/board";
import { Button, Field, Note } from "./kit";
import { useForgetPrivate, type Private } from "./PrivateTalk";
import { Sheet } from "./Sheet";
import { useTheme, type Theme } from "./theme";
import { useToolName } from "./toolName";

/** Points shown on the pill; the number beside them counts every card. */
const POINTS = 5;

const colorOf = (tone: CardTone, theme: Theme) =>
  ({ work: theme.accent, wait: theme.warn, wrong: theme.danger, new: theme.ok, rest: theme.muted })[tone];

export function RequestPill({
  cards,
  current,
  onOpen,
  onNew,
}: {
  cards: RequestCard[];
  /** The card of what is on screen. */
  current: string | null;
  onOpen: (request: Opened) => void;
  onNew: () => void;
}) {
  const t = useTranslations("cards");
  const pick = useTranslations("pick");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const away = usePutAway();
  const [words, setWords] = useState("");
  const [asked, setAsked] = useState("");
  const found = useFoundRequests(asked);
  const down = useCardsDown(cards);
  if (cards.length === 0 && !open) return null;
  const close = () => setOpen(false);
  const show = (request: Opened) => {
    close();
    onOpen(request);
  };
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => setOpen(true)}
        hitSlop={6}
        style={[styles.pill, { borderColor: theme.line, backgroundColor: theme.surface }]}
      >
        <View style={styles.points} importantForAccessibility="no-hide-descendants">
          {cards.slice(0, POINTS).map((c) => (
            <View key={c.id} style={[styles.point, { backgroundColor: colorOf(toneOf(c), theme) }]} />
          ))}
        </View>
        <Text style={[styles.small, { color: theme.text }]}>{t("topics", { count: cards.length })}</Text>
      </Pressable>
      <Sheet open={open} title={t("title")} close={pick("close")} closeLabel={t("close")} onClose={close}>
        <Button
          kind="plain"
          label={t("new")}
          onPress={() => {
            close();
            onNew();
          }}
        />
        <Field
          label={t("search")}
          value={words}
          maxLength={200}
          onChangeText={(v) => {
            setWords(v);
            if (!v.trim()) setAsked("");
          }}
          returnKeyType="search"
          onSubmitEditing={() => setAsked(words.trim())}
        />
        {asked && found.isError && <Note tone="danger">{found.error.message}</Note>}
        {asked && found.data?.length === 0 && <Note>{t("noneFound")}</Note>}
        {away.isError && <Note tone="danger">{away.error.message}</Note>}
        <ScrollView style={styles.list} contentContainerStyle={styles.cards}>
          {asked
            ? found.data?.map((r) => (
                <Found
                  key={r.run_id}
                  request={r}
                  onOpen={() => show({ ...r, title: r.title ?? r.question })}
                />
              ))
            : down.cards.map((card) => (
                <Item
                  key={card.id}
                  card={card}
                  current={card.id === current}
                  onOpen={() => show(card)}
                  onAway={() => away.mutate(card.id)}
                />
              ))}
          {!asked && down.more && (
            <Button kind="plain" label={t("more")} busy={down.busy} onPress={down.next} />
          )}
        </ScrollView>
      </Sheet>
    </>
  );
}

/** A request that was found, with the words that made it so. */
function Found({ request, onOpen }: { request: Schemas["FoundRequest"]; onOpen: () => void }) {
  const t = useTranslations("cards");
  const theme = useTheme();
  const state = t(`state.${stateOf(request)}`);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t("openLabel", { title: request.question, state })}
      onPress={onOpen}
      style={[styles.card, styles.found, { borderColor: theme.line, backgroundColor: theme.bg }]}
    >
      <View style={styles.line}>
        <View style={[styles.point, { backgroundColor: colorOf(toneOf(request), theme) }]} />
        <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
          {request.question}
        </Text>
      </View>
      <Text numberOfLines={3} style={[styles.small, { color: theme.muted }]}>
        {request.excerpt}
      </Text>
    </Pressable>
  );
}

/** One topic: where its request is at, its title, and its steps in miniature. */
function Item({
  card,
  current,
  onOpen,
  onAway,
}: {
  card: RequestCard;
  current: boolean;
  onOpen: () => void;
  onAway: () => void;
}) {
  const t = useTranslations("cards");
  const tp = useTranslations("private");
  const format = useFormatter();
  const theme = useTheme();
  const toolName = useToolName();
  const forget = useForgetPrivate();
  const secret = card.private;
  const color = colorOf(toneOf(card), theme);
  // Actions of one tool that follow each other are one step.
  const stages = stagesOf(progressOf(card), (s) => s.tool ?? s.kind);
  const { at, count } = stepOf(stages);
  const from = stages[at - 1]?.from;
  const last = from?.kind === "actions" ? from.steps.at(-1) : undefined;
  const doing = from?.kind === "plan" ? from.title : last ? toolName(last.tool, last.title) : null;
  const state = t(`state.${stateOf(card)}`);
  const said = [
    secret && tp(`chip.${secret.how as Private}`),
    state,
    !isOver(card) && doing && t("step", { at, count, title: doing }),
    secret &&
      isOver(card) &&
      t("gone", { time: format.relativeTime(new Date(secret.deleted_at), new Date()) }),
    card.requests > 1 && t("count", { count: card.requests }),
  ].filter(Boolean);
  const fill: Record<StageState, string> = {
    todo: theme.line,
    now: color,
    waiting: color,
    paused: color,
    failed: color,
    stopped: color,
    done: theme.muted,
  };
  return (
    <View
      style={[
        styles.card,
        { borderColor: current ? theme.accent : theme.line, backgroundColor: theme.bg },
        // The less time it has left, the more it fades (ADR-0118); never so much that it cannot be read.
        secret && [styles.secret, { opacity: 0.65 + 0.35 * timeLeft(secret) }],
      ]}
    >
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t("openLabel", { title: card.title, state })}
        accessibilityState={{ selected: current }}
        onPress={onOpen}
        style={styles.open}
      >
        <View style={styles.line}>
          <View style={[styles.point, { backgroundColor: color }]} />
          <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
            {card.title}
          </Text>
        </View>
        <Text numberOfLines={2} style={[styles.small, { color: theme.muted }]}>
          {said.join(" · ")}
        </Text>
        <View style={styles.steps}>
          {stages.map((s) => (
            <View key={s.id} style={[styles.step, { backgroundColor: fill[s.state] }]} />
          ))}
        </View>
      </Pressable>
      {isOver(card) && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={
            secret ? `${tp("deleteNow")}: ${card.title}` : t("putAway", { title: card.title })
          }
          onPress={() => (secret ? forget(card.conversation_id) : onAway())}
          style={styles.away}
        >
          <Text style={[styles.cross, { color: theme.muted }]}>×</Text>
        </Pressable>
      )}
    </View>
  );
}

/** The topic the next message goes on with, after its card was opened, and the way out of it. */
export function TopicChip({ title, onLeave }: { title: string; onLeave: () => void }) {
  const t = useTranslations("cards.held");
  const theme = useTheme();
  return (
    <View style={[styles.chip, { borderColor: theme.accent }]}>
      <Text
        numberOfLines={1}
        accessibilityHint={t("about")}
        style={[styles.small, styles.shrink, { color: theme.accent }]}
      >
        {t("label", { title })}
      </Text>
      <Pressable accessibilityRole="button" accessibilityLabel={t("leave")} hitSlop={10} onPress={onLeave}>
        <Text style={[styles.cross, { color: theme.accent }]}>×</Text>
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  pill: {
    alignSelf: "center",
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    minHeight: 36,
    borderWidth: 1,
    borderRadius: 18,
    paddingHorizontal: 14,
    marginVertical: 6,
  },
  points: { flexDirection: "row", gap: 4 },
  point: { width: 9, height: 9, borderRadius: 5 },
  small: { fontSize: 13, lineHeight: 18 },
  shrink: { flexShrink: 1 },
  list: { flexGrow: 0 },
  cards: { gap: 10 },
  card: { flexDirection: "row", borderWidth: 1, borderRadius: 14 },
  secret: { borderStyle: "dashed" },
  open: { flex: 1, padding: 12, gap: 6 },
  found: { flexDirection: "column", padding: 12, gap: 6 },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  title: { flex: 1, fontSize: 16, fontWeight: "600" },
  steps: { flexDirection: "row", gap: 3 },
  step: { flex: 1, maxWidth: 40, height: 4, borderRadius: 2 },
  away: { width: 48, alignItems: "center", justifyContent: "center" },
  cross: { fontSize: 20, lineHeight: 22 },
  chip: {
    alignSelf: "flex-start",
    maxWidth: "100%",
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    borderWidth: 1,
    borderRadius: 16,
    paddingHorizontal: 12,
    paddingVertical: 4,
  },
});
