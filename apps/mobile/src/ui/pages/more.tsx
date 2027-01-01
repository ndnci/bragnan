/** A map, a checklist, a poll, buttons and an album on a page (ADR-0288): the same as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import {
  counted,
  ITEM_WORDS,
  listed,
  MOST_ITEMS,
  pointsOf,
  pressed as pressedWorth,
  type Act,
  type Listed,
  type TileButton,
  type TileConfig,
} from "@bragnan/client/pages";
import { writeDay } from "@bragnan/client/values";
import { unwrap } from "@bragnan/sdk";
import { mayChange, useChangeItem, usePages, type ItemChange, type Page, type PageTile } from "@/pages";
import { useApi, useApp } from "@/state";
import { useWhere } from "@/where";
import { MapOf } from "../answer/Map";
import { useFailure } from "../failure";
import { Icon, type IconName } from "../icons";
import { Actions, Button, IconButton, Note, Notice } from "../kit";
import { Grid } from "../pictures";
import { TileSkeleton } from "./Waiting";
import { mix, useTheme } from "../theme";
import { Text, TextInput } from "../Text";
import { usePageData, useWriteValue } from "./data";
import { Failed } from "./parts";

/** Places of its own and of the data of the page, on the same map as in an answer. */
export function MapTile({ config }: { config: TileConfig }) {
  const t = useTranslations("shared.pages.map");
  const locale = useLocale();
  const { values } = usePageData();
  const { at, state, ask } = useWhere(!!config.me);
  const points = pointsOf(config, values, (iso) => writeDay(iso, locale) ?? iso);
  const here = at ? { ...at, label: t("here") } : undefined;
  return (
    <View style={styles.rows}>
      {points.length > 0 || here ? (
        <MapOf points={points} way={config.way} here={here} />
      ) : (
        <Note>{t("none")}</Note>
      )}
      {(state === "asks" || state === "waits") && (
        <Actions>
          <Button
            small
            kind="light"
            icon="place"
            label={t("see")}
            accessibilityHint={t("meAbout")}
            busy={state === "waits"}
            onPress={ask}
          />
        </Actions>
      )}
      {state === "refused" && <Notice>{t("refusedPhone")}</Notice>}
      {state === "late" && <Notice>{t("late")}</Notice>}
    </View>
  );
}

/** A box or a round to press, and its words. */
function Tick({
  round,
  on,
  tone,
  words,
  under,
  off,
  onPress,
}: {
  round?: boolean;
  on: boolean;
  tone: string;
  words: string;
  under?: string | null;
  /** It is only read. */
  off?: boolean;
  onPress: () => void;
}) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole={round ? "radio" : "checkbox"}
      accessibilityState={{ checked: on, disabled: off }}
      accessibilityLabel={[words, under].filter(Boolean).join(", ")}
      disabled={off}
      onPress={onPress}
      style={styles.tick}
    >
      <View
        style={[
          styles.box,
          round && styles.round,
          { borderColor: on ? tone : theme.muted, backgroundColor: on ? tone : "transparent" },
        ]}
      >
        {on && <Icon name="check" color={theme.surface} size={14} />}
      </View>
      <View style={styles.grow}>
        <Text
          style={[
            styles.words,
            { color: on && !round ? theme.muted : theme.text },
            on && !round && styles.struck,
          ]}
        >
          {words}
        </Text>
        {under ? <Note>{under}</Note> : null}
      </View>
    </Pressable>
  );
}

/** What there is to do or to bring: each line is ticked, added and taken away here. */
export function ChecklistTile({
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
  const t = useTranslations("shared.pages.checklist");
  const theme = useTheme();
  const change = useChangeItem(page.id);
  const { left, done } = listed(config, tile.marks);
  const [typed, setTyped] = useState("");
  const may = mayChange(page);
  const does = (body: Omit<ItemChange, "tile">) => change.mutate({ tile: tile.id, ...body });
  const line = (i: Listed, ticked: boolean) => (
    <View key={i.id} style={styles.between}>
      <Tick
        on={ticked}
        tone={tone}
        words={i.text}
        under={ticked && i.by ? t("by", { name: i.by }) : null}
        off={!may}
        onPress={() => does({ item: i.id, on: !ticked })}
      />
      {may && (
        <IconButton
          icon="close"
          label={t("remove", { name: i.text })}
          onPress={() => does({ item: i.id, remove: true })}
        />
      )}
    </View>
  );
  const add = () => {
    if (!typed.trim()) return;
    does({ add: typed.trim() });
    setTyped("");
  };
  return (
    <View style={styles.rows}>
      {change.isError && <Failed error={change.error} />}
      {left.length + done.length === 0 && <Note>{t("none")}</Note>}
      {left.map((i) => line(i, false))}
      {may && left.length + done.length >= MOST_ITEMS && <Note>{t("full", { max: MOST_ITEMS })}</Note>}
      {may && left.length + done.length < MOST_ITEMS && (
        <View style={styles.between}>
          <TextInput
            accessibilityLabel={t("add")}
            placeholder={t("add")}
            placeholderTextColor={theme.muted}
            maxLength={ITEM_WORDS}
            value={typed}
            submitBehavior="submit"
            returnKeyType="done"
            onChangeText={setTyped}
            onSubmitEditing={add}
            style={[styles.add, { color: theme.text, borderColor: theme.line, backgroundColor: theme.bg }]}
          />
          {typed.trim() !== "" && <IconButton icon="plus" tone="accent" label={t("add")} onPress={add} />}
        </View>
      )}
      {done.length > 0 && <Note strong>{t("done", { count: done.length })}</Note>}
      {done.map((i) => line(i, true))}
    </View>
  );
}

/** A question and its votes. Whoever sees the page votes for themselves, and everyone sees who chose what. */
export function PollTile({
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
  const t = useTranslations("shared.pages.poll");
  const theme = useTheme();
  const change = useChangeItem(page.id);
  const { choices, votes } = counted(config, tile.marks);
  return (
    <View style={styles.rows}>
      <Text accessibilityRole="header" style={[styles.question, { color: theme.text }]}>
        {config.text}
      </Text>
      {change.isError && <Failed error={change.error} />}
      {choices.map((c) => (
        <View key={c.id} style={styles.choice}>
          <View style={styles.between}>
            <Tick
              round={!config.many}
              on={c.mine}
              tone={tone}
              words={c.text}
              under={[...(c.mine ? [t("you")] : []), ...c.names].join(", ") || null}
              onPress={() => change.mutate({ tile: tile.id, item: c.id, on: !c.mine })}
            />
            <Text style={[styles.votes, { color: theme.muted }]}>{c.votes}</Text>
          </View>
          <View style={[styles.bar, { backgroundColor: mix(tone, theme.surface, 0.16) }]}>
            <View style={[styles.bar, { backgroundColor: tone, width: `${c.share * 100}%` }]} />
          </View>
        </View>
      ))}
      <Note>{t("votes", { count: votes })}</Note>
    </View>
  );
}

export const ACT_ICONS: Record<Act, IconName> = {
  page: "pages",
  value: "data",
  ask: "ask",
  automation: "repeat",
};

/** Buttons a person made; what each does is said under those that cannot be pressed, and to a screen reader for the others. */
export function ButtonsTile({ buttons }: { buttons: readonly TileButton[] }) {
  const t = useTranslations("shared.pages.buttons");
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const failure = useFailure();
  const wants = (act: Act) => buttons.some((b) => b.act === act);
  const pages = usePages(wants("page"));
  const automations = useQuery({
    queryKey: ["automations", instance?.id],
    enabled: wants("automation"),
    queryFn: () => unwrap(api.GET("/api/v1/automations")),
  });
  const [ran, setRan] = useState<string | null>(null);
  const run = useMutation({
    mutationFn: ({ id }: { id: string; name: string }) =>
      unwrap(api.POST("/api/v1/automations/{id}/run", { params: { path: { id } } })),
    onSuccess: (_, { name }) => setRan(name),
  });
  const { values, change } = usePageData();
  const write = useWriteValue();

  const pressOf = (b: TileButton): { info?: string; reason?: string; run?: () => void } => {
    switch (b.act) {
      case "page": {
        const page = pages.data?.find((p) => p.id === b.page_id);
        if (!page) return pages.data ? { reason: t("gone.page") } : {};
        return {
          info: t("does.page", { name: page.name }),
          run: () => router.push({ pathname: "/page/[id]", params: { id: page.id } }),
        };
      }
      case "automation": {
        const one = automations.data?.find((a) => a.id === b.automation_id);
        if (!one) return automations.data ? { reason: t("gone.automation") } : {};
        return {
          info: t("does.automation", { name: one.name }),
          run: () => run.mutate({ id: one.id, name: one.name }),
        };
      }
      case "ask":
        return {
          info: `${t("does.ask")} “${b.text ?? ""}”`,
          run: () => router.navigate({ pathname: "/chat", params: { write: b.text ?? "" } }),
        };
      case "value": {
        const v = values.find((x) => x.name === b.value);
        const { id } = v ?? {};
        if (!v || !id || !change || v.source || v.access === "see") return { reason: t("gone.value") };
        const name = v.label ?? v.name;
        const written = (value: unknown) => write({ ...v, value }) ?? t("nothing");
        return {
          info:
            b.add !== undefined
              ? t("does.plus", {
                  name,
                  amount: `${b.add > 0 ? "+" : ""}${written(b.add)}`,
                  worth: written(v.value),
                })
              : b.set !== undefined
                ? t("does.put", { name, worth: written(b.set) })
                : t("does.turn", { name }),
          run: () => {
            const worth = pressedWorth(b, v);
            if (worth !== undefined) change(id, worth);
          },
        };
      }
    }
  };
  const all = buttons.map((b) => ({ ...b, ...pressOf(b) }));
  const reasons = all.flatMap((b) => (b.reason ? [`${b.name}: ${b.reason}`] : []));
  return (
    <View style={styles.rows}>
      <Actions>
        {all.map((b, i) => (
          <Button
            key={i}
            kind="light"
            icon={ACT_ICONS[b.act]}
            label={b.name}
            accessibilityHint={b.info}
            disabled={!b.run}
            busy={run.isPending && b.act === "automation" && run.variables?.id === b.automation_id}
            onPress={() => b.run?.()}
          />
        ))}
      </Actions>
      {reasons.map((r) => (
        <Note key={r}>{r}</Note>
      ))}
      {run.isError && <Notice tone="danger">{failure(run.error)}</Notice>}
      {ran !== null && !run.isPending && !run.isError && <Note tone="ok">{t("ran", { name: ran })}</Note>}
    </View>
  );
}

/** Pictures of one album drawn at once: the others are in its folder. */
const DRAWN = 30;

/** The pictures of a folder, the last one first. */
export function AlbumTile({ folder }: { folder: string }) {
  const t = useTranslations("shared.pages.album");
  const api = useApi();
  const { instance } = useApp();
  const found = useQuery({
    queryKey: ["files", instance?.id, "folder", folder],
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: { folder_id: folder } } })),
  });
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="album" />;
  const pictures = found.data.files
    .filter((f) => f.mime.startsWith("image/"))
    .sort((a, b) => b.created_at.localeCompare(a.created_at));
  if (pictures.length === 0) return <Note>{t("none")}</Note>;
  return (
    <View style={styles.rows}>
      <Grid pictures={pictures.slice(0, DRAWN).map((f) => ({ file: f.id }))} />
      {pictures.length > DRAWN && <Note>{t("more", { shown: DRAWN, total: pictures.length })}</Note>}
    </View>
  );
}

const styles = StyleSheet.create({
  rows: { gap: 10 },
  grow: { flex: 1 },
  between: { flexDirection: "row", alignItems: "center", gap: 6 },
  tick: {
    flex: 1,
    flexDirection: "row",
    alignItems: "flex-start",
    gap: 10,
    minHeight: 36,
    paddingVertical: 6,
  },
  box: {
    width: 22,
    height: 22,
    borderWidth: 1.5,
    borderRadius: 7,
    alignItems: "center",
    justifyContent: "center",
  },
  round: { borderRadius: 11 },
  words: { fontSize: 15, lineHeight: 22 },
  struck: { textDecorationLine: "line-through" },
  add: { flex: 1, minHeight: 42, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 15 },
  question: { fontSize: 16, lineHeight: 23, fontWeight: "600" },
  choice: { gap: 4 },
  votes: { fontSize: 15, fontVariant: ["tabular-nums"] },
  bar: { height: 6, borderRadius: 3 },
});
