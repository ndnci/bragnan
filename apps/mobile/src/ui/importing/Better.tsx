/** What Bragnan would do itself instead of what the other assistant used, a card each with a box (ADR-0239). */
import { useState } from "react";
import { Linking, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import {
  betterOf,
  isPicked,
  pick,
  pickedIds,
  waitingOf,
  type Better as Proposal,
  type Picks,
} from "@bragnan/client/imports";
import { dataState, ofCard, type DataCopy } from "@bragnan/client/copies";
import type { Schemas } from "@bragnan/sdk";
import { useCopies } from "@/copies";
import { useApp } from "@/state";
import { Icon, type IconName } from "../icons";
import { Badge, Button, Label, Note, Notice } from "../kit";
import { CopyState } from "../tables/CopyState";
import { mix, useTheme } from "../theme";
import { Tick } from "./Cards";
import { Text } from "@/ui/Text";

const ICONS: Record<Proposal["place"], IconName> = {
  calendar: "calendar",
  contacts: "people",
  mail: "mail",
  tables: "table",
  notes: "write",
  tasks: "tasks",
  goals: "place",
  automations: "repeat",
  files: "files",
  vault: "key",
  web_search: "search",
  browser: "web",
  memory: "memory",
  voice: "mic",
  apis: "api",
  workshop: "tool",
  github: "github",
  computers: "computer",
  apps: "apps",
  creation: "create",
};

/** Sentences said one after the other: each ends once, whether or not it came with its own full stop. */
const read = (...said: (string | undefined)[]) =>
  said.flatMap((one) => (one ? [/\p{P}$/u.test(one) ? one : `${one}.`] : [])).join(" ");

function BetterCard({
  proposal: p,
  copies,
  ticked,
  onTick,
}: {
  proposal: Proposal;
  /** Of its data, once they are started. */
  copies: DataCopy[];
  /** Null when there is nothing to choose any more. */
  ticked: boolean | null;
  onTick: (on: boolean) => void;
}) {
  const t = useTranslations("shared.imports.better");
  const theme = useTheme();
  const tone = ticked === false ? theme.muted : theme.accent;
  const state = dataState(copies) ?? p.state;
  const card = (
    <>
      <View style={styles.top}>
        <View style={[styles.mark, { backgroundColor: mix(tone, theme.surface, 0.14) }]}>
          <Icon name={ICONS[p.place]} color={tone} size={20} />
        </View>
        <View style={styles.fill}>
          <Text style={[styles.place, { color: theme.text }]}>{t(`places.${p.place}`)}</Text>
          <Text style={[styles.second, { color: theme.muted }]}>
            {t("insteadOf", { what: p.instead_of })}
          </Text>
        </View>
        {state !== "proposed" && (
          <Badge tone={state === "not_done" || state === "held" ? "warn" : "ok"}>{t(`state.${state}`)}</Badge>
        )}
        {ticked !== null && <Tick on={ticked} />}
      </View>
      <Text style={[styles.title, { color: theme.text }]}>{p.title}</Text>
      <Note>{p.what}</Note>
      {p.note && p.state !== "done" && <Aside warning={p.note.warning}>{p.note.text}</Aside>}
      {p.outcome && <Notice tone={p.state === "done" ? "ok" : "warn"}>{p.outcome}</Notice>}
    </>
  );
  const look = [
    styles.card,
    { backgroundColor: theme.surface, borderColor: ticked ? theme.accent : theme.line },
    ticked === false && styles.aside,
  ];
  // Beside the box to tick, never in it: they have buttons of their own.
  const data = (
    <>
      {p.data && copies.length === 0 && p.state !== "done" && <Data data={p.data} />}
      {copies.map((c) => (
        <CopyState key={c.id} of={c} opens />
      ))}
    </>
  );
  if (ticked === null)
    return (
      <View style={look}>
        {card}
        {data}
      </View>
    );
  return (
    <View style={look}>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityState={{ checked: ticked }}
        accessibilityLabel={read(t("tick", { title: p.title }), p.what, p.note?.text)}
        onPress={() => onTick(!ticked)}
        style={styles.inside}
      >
        {card}
      </Pressable>
      {data}
    </View>
  );
}

/** Whether what the service holds can come too, and the key it lacks (ADR-0243). */
function Data({ data }: { data: NonNullable<Proposal["data"]> }) {
  const t = useTranslations("shared.imports.better.data");
  const { session } = useApp();
  const site = session?.instance.url.replace(/\/$/, "");
  const service = data.name;
  const lacks = data.key === "missing" || data.key === "refused";
  return (
    <>
      <Notice tone={data.key === "works" ? "ok" : "warn"}>
        {read(
          t(data.key, { service }),
          data.key === "works" ? t("worksInfo", { service }) : undefined,
          data.key === "missing" ? t("missingInfo") : undefined,
        )}
      </Notice>
      {lacks && site && (
        <Button
          small
          kind="plain"
          label={t("add")}
          onPress={() => void Linking.openURL(`${site}/account/apis`).catch(() => undefined)}
        />
      )}
    </>
  );
}

/** What to know first: a warning, or only good to know. */
function Aside({ warning, children }: { warning: boolean; children: string }) {
  const theme = useTheme();
  if (warning) return <Notice tone="warn">{children}</Notice>;
  return (
    <View style={[styles.know, { backgroundColor: mix(theme.accent, theme.surface, 0.1) }]}>
      <Icon name="spark" color={theme.accent} size={16} />
      <View style={styles.fill}>
        <Note>{children}</Note>
      </View>
    </View>
  );
}

/** Before the import: what is ticked is done with the rest of the work. */
export function BetterBefore({
  item,
  proposals,
  ticked,
  onTick,
}: {
  item: string;
  proposals: Proposal[];
  ticked: (p: Proposal) => boolean;
  onTick: (p: Proposal, on: boolean) => void;
}) {
  const t = useTranslations("shared.imports.better");
  const copies = useCopies().data;
  if (proposals.length === 0) return null;
  return (
    <View style={styles.all}>
      <Label>{t("title")}</Label>
      <Note>{t("intro")}</Note>
      {proposals.map((p) => (
        <BetterCard
          key={p.id}
          proposal={p}
          copies={ofCard(copies, item, p.id)}
          ticked={ticked(p)}
          onTick={(on) => onTick(p, on)}
        />
      ))}
    </View>
  );
}

/** Once it is done: what became of each, and those that can still be asked for. */
export function BetterAfter({
  item,
  offered,
  asking,
  onAsk,
}: {
  item: Schemas["AgentImport"];
  offered: boolean;
  asking: boolean;
  onAsk: (text: string, proposals: string[]) => void;
}) {
  const t = useTranslations("shared.imports.better");
  const [picks, setPicks] = useState<Picks>({});
  const copies = useCopies().data;
  // Nothing is ticked by itself any more: they had the choice before.
  const waiting = (offered && !item.busy ? waitingOf(item) : []).map((p) => ({ ...p, advised: false }));
  const chosen = waiting.filter((p) => isPicked(picks, p));
  const all = betterOf(item);
  if (all.length === 0) return null;
  return (
    <View style={styles.all}>
      <Label>{t("title")}</Label>
      <Note>{t(waiting.length > 0 ? "introMore" : "introAfter")}</Note>
      {all.map((p) => {
        const open = waiting.find((w) => w.id === p.id);
        return (
          <BetterCard
            key={p.id}
            proposal={p}
            copies={ofCard(copies, item.id, p.id)}
            ticked={open ? isPicked(picks, open) : null}
            onTick={(on) => setPicks((now) => pick(now, p, on))}
          />
        );
      })}
      {chosen.length > 0 && (
        <>
          <Button
            label={t("do", { count: chosen.length })}
            busy={asking}
            onPress={() =>
              onAsk(t("ask", { list: chosen.map((p) => p.title).join(", ") }), pickedIds(waiting, picks))
            }
          />
          <Note>{t("doInfo")}</Note>
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 10 },
  card: {
    borderWidth: 1,
    // Said: Android keeps the dashes of a border that stops naming its style.
    borderStyle: "solid",
    borderRadius: 16,
    padding: 12,
    gap: 8,
  },
  inside: { gap: 8 },
  aside: { borderStyle: "dashed" },
  top: { flexDirection: "row", alignItems: "center", gap: 10 },
  fill: { flex: 1 },
  mark: { width: 36, height: 36, borderRadius: 11, alignItems: "center", justifyContent: "center" },
  place: { fontSize: 14, fontWeight: "500" },
  second: { fontSize: 12, lineHeight: 16 },
  title: { fontSize: 15, lineHeight: 20, fontWeight: "600" },
  know: { flexDirection: "row", gap: 8, borderRadius: 12, padding: 10 },
});
