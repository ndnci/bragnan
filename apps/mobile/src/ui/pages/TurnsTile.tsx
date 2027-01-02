/** Whose turn it is to do something, and who comes after (ADR-0304): the same as on the web. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { addDays, utc } from "@bragnan/client/calendar";
import { localDay } from "@bragnan/client/health";
import { type TileConfig, type TileItem } from "@bragnan/client/pages";
import {
  DUTY_WORDS,
  keyOf,
  MOST_EACH,
  RHYTHMS,
  rhythmOf,
  turnInForm,
  turnNow,
  type Rhythm,
  type Turn,
  type TurnNow,
} from "@bragnan/client/turns";
import { mayChange, useChangeItem, useSaveTile, useTellTurns, type Page, type PageTile } from "@/pages";
import { Button, Field, Label, Note } from "../kit";
import { Pick, PickDate, PickList } from "../Pick";
import { Sheet } from "../Sheet";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";
import { Failed } from "./parts";
import { PeopleField } from "./PeopleField";
import { useTick } from "./small";

/** Who may change the page says that it is done, passes or exchanges. */
export function TurnsTile({
  page,
  tile,
  config,
  tone,
}: {
  page: Page;
  tile: PageTile;
  config: TileConfig;
  tone: string;
}) {
  const t = useTranslations("shared.pages");
  const tc = useTranslations("common");
  const today = localDay(new Date(useTick(60_000)));
  const change = useChangeItem(page.id);
  const back = useSaveTile();
  /** What the last press of this person did, to take back. */
  const [did, setDid] = useState<{ said: string; before: Turn } | null>(null);
  const [swaps, setSwaps] = useState(false);
  const now = turnNow(config, today);
  if (!now || !config.turn) return null;
  const who = now.who;
  const act = (turn: "done" | "skip" | "swap", said: string, other?: TileItem) => {
    const before = config.turn!;
    change.mutate(
      { tile: tile.id, turn, item: who.id, day: today, with: other?.id },
      { onSuccess: () => setDid({ said, before }) },
    );
  };
  const undo = () =>
    back.mutate(
      {
        page: page.id,
        tile: tile.id,
        config: { ...config, turn: did!.before } as unknown as Record<string, never>,
      },
      { onSuccess: () => setDid(null) },
    );
  const busy = change.isPending || back.isPending;
  const others = (config.items ?? []).filter((p) => p !== who);
  return (
    <View style={styles.all}>
      <Whose now={now} config={config} today={today} tone={tone} />
      {(change.isError || back.isError) && <Failed error={change.error ?? back.error} />}
      {mayChange(page) && (
        <View style={styles.ways}>
          {rhythmOf(config) === "done" && (
            <Button
              small
              icon="check"
              disabled={busy}
              label={t("turns.done")}
              accessibilityHint={t("turnInfo.done")}
              onPress={() => act("done", t("turns.didDone", { name: who.text }))}
            />
          )}
          <Button
            small
            kind="neutral"
            icon="skip"
            disabled={busy}
            label={t("turns.skip")}
            accessibilityHint={t("turnInfo.skip")}
            onPress={() => act("skip", t("turns.didSkip", { name: who.text }))}
          />
          <Button
            small
            kind="neutral"
            icon="exchange"
            disabled={busy}
            label={t("turns.swap")}
            accessibilityHint={t("turnInfo.swap")}
            onPress={() => setSwaps(true)}
          />
        </View>
      )}
      {did && (
        <View style={styles.did}>
          <Note tone="ok">{did.said}</Note>
          <Button
            small
            kind="plain"
            disabled={busy}
            label={t("turns.undo")}
            accessibilityHint={t("turnInfo.undo")}
            onPress={undo}
          />
        </View>
      )}
      {tile.told != null && <Told page={page} tile={tile} told={tile.told} />}
      <Sheet open={swaps} title={t("turns.with")} close={tc("cancel")} onClose={() => setSwaps(false)}>
        <Note>{t("turnInfo.swap")}</Note>
        <PickList
          options={others.map((p) => ({ value: keyOf(p), label: p.text }))}
          chosen={[]}
          onPick={(key) => {
            const other = others.find((p) => keyOf(p) === key);
            setSwaps(false);
            if (other) act("swap", t("turns.didSwap", { name: who.text, other: other.text }), other);
          }}
        />
      </Sheet>
    </View>
  );
}

/** Whoever takes part under their account is told of their turns, until they say otherwise, and again when they want. */
function Told({ page, tile, told }: { page: Page; tile: PageTile; told: boolean }) {
  const t = useTranslations("shared.pages");
  const tell = useTellTurns(page.id);
  return (
    <View style={styles.told}>
      <View style={styles.said}>
        <Note>{t(told ? "turns.told" : "turns.untold")}</Note>
      </View>
      <Button
        small
        kind="plain"
        icon={told ? "bellOff" : "bell"}
        disabled={tell.isPending}
        label={t(told ? "turns.quiet" : "turns.tell")}
        accessibilityHint={t(told ? "turnInfo.quiet" : "turnInfo.tell")}
        onPress={() => tell.mutate({ tile: tile.id, on: !told })}
      />
      {tell.isError && <Failed error={tell.error} />}
    </View>
  );
}

function Whose({
  now,
  config,
  today,
  tone,
}: {
  now: TurnNow;
  config: TileConfig;
  today: string;
  tone: string;
}) {
  const t = useTranslations("shared.pages.turns");
  const theme = useTheme();
  const format = useFormatter();
  const day = (d: string) =>
    format.dateTime(utc(d), { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });
  const last = now.until && addDays(now.until, -1);
  const until = now.ahead
    ? t("from", { day: day(now.since!) })
    : last
      ? last === today
        ? t("lastDay")
        : t("until", { day: day(last) })
      : config.turn?.done && t("lastDone", { day: day(config.turn.done) });
  return (
    <>
      <View accessible style={styles.who}>
        <View style={[styles.mark, { backgroundColor: mix(tone, theme.surface, 0.16) }]}>
          <Text
            accessibilityElementsHidden
            importantForAccessibility="no"
            style={[styles.letter, { color: tone }]}
          >
            {[...now.who.text][0]?.toUpperCase()}
          </Text>
        </View>
        <View style={styles.said}>
          <Text style={[styles.name, { color: theme.text }]}>{now.who.text}</Text>
          {until ? <Note>{until}</Note> : null}
        </View>
      </View>
      {now.then.length > 0 && (
        <View accessibilityLabel={t("after")} style={styles.then}>
          {now.then.map(({ who, day: from }) => (
            <View key={keyOf(who)} accessible style={styles.after}>
              <Text numberOfLines={1} style={[styles.other, { color: theme.text }]}>
                {who.text}
              </Text>
              {from && (
                <Text style={[styles.when, { color: theme.muted }]}>
                  {format.dateTime(utc(from), { day: "numeric", month: "short", timeZone: "UTC" })}
                </Text>
              )}
            </View>
          ))}
        </View>
      )}
    </>
  );
}

/** What there is to do, who does it in which order, how the turn goes on, and whose it is now. */
export function TurnFields({ page, config, onChange }: Part & { page: Page }) {
  const t = useTranslations("shared.pages.turns");
  const [today] = useState(() => localDay(new Date()));
  // As it was when the form was opened: until somebody says whose turn it is, it stays that of the same person.
  const [was] = useState(config);
  const [each, setEach] = useState(String(config.each ?? 1));
  const people = config.items ?? [];
  const every = rhythmOf(config);
  const { who, since } = turnInForm(config, was, today);
  const say = (said: Partial<Turn>) =>
    onChange({ ...config, turn: { from: since, ...(who && { first: keyOf(who) }), ...said } });
  return (
    <>
      <Field
        label={t("duty")}
        placeholder={t("dutyHint")}
        maxLength={DUTY_WORDS}
        value={config.text ?? ""}
        onChangeText={(duty) => onChange({ ...config, text: duty })}
      />
      <PeopleField page={page.id} was={was} config={config} onChange={onChange} />
      <Pick
        titled
        label={t("rhythm")}
        options={RHYTHMS.map((r) => ({ value: r, label: t(`rhythms.${r}`) }))}
        chosen={[every]}
        onChange={([r]) => {
          if (r === "done") setEach("1");
          onChange({ ...config, every: r as Rhythm, ...(r === "done" && { each: 1 }) });
        }}
      />
      {every !== "done" && (
        <Field
          label={t(`each.${every}`)}
          keyboardType="number-pad"
          maxLength={2}
          value={each}
          onChangeText={(typed) => {
            const digits = typed.replace(/\D/g, "");
            const n = digits && Math.min(Math.max(Number(digits), 1), MOST_EACH);
            setEach(String(n));
            onChange({ ...config, each: n || 1 });
          }}
        />
      )}
      {who && (
        <Pick
          titled
          label={t("now")}
          options={[...new Map(people.map((p) => [keyOf(p), { value: keyOf(p), label: p.text }])).values()]}
          chosen={[keyOf(who)]}
          onChange={([key]) => key && say({ first: key })}
        />
      )}
      {who && every !== "done" && (
        <View style={styles.field}>
          <Label>{t("since")}</Label>
          <PickDate label={t("since")} value={since} onChange={(from) => say({ from })} />
        </View>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  all: { gap: 12, paddingTop: 2 },
  who: { flexDirection: "row", alignItems: "center", gap: 12 },
  mark: { width: 48, height: 48, borderRadius: 24, alignItems: "center", justifyContent: "center" },
  letter: { fontSize: 20, lineHeight: 26, fontWeight: "600" },
  said: { flex: 1 },
  name: { fontSize: 18, lineHeight: 24, fontWeight: "600" },
  then: { gap: 4 },
  after: { flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", gap: 12 },
  other: { flexShrink: 1, fontSize: 14, lineHeight: 21 },
  when: { fontSize: 13, lineHeight: 19, fontVariant: ["tabular-nums"] },
  ways: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  did: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  told: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  field: { gap: 6 },
});
