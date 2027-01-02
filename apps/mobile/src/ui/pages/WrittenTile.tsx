/** A text that Bragnan writes again as often as its owner says, or what another automation of theirs last answered (ADR-0307), as on
 *  the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import {
  draftOfKept,
  FIRST_KEPT,
  KEPT_ASKS,
  KEPT_HOURS,
  keptOf,
  standingOf,
  type KeptDraft,
  type KeptText,
} from "@bragnan/client/kept";
import { formatMoney } from "@bragnan/client/money";
import type { TileConfig } from "@bragnan/client/pages";
import { hourIn } from "@bragnan/client/timeline";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useKeptAgain, useKeptText, useSaveKeptText } from "@/kept";
import type { PageTile } from "@/pages";
import { useApi, useApp } from "@/state";
import { AnswerValues } from "../answer/context";
import { useRefused } from "../failure";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { Markdown } from "../Markdown";
import { Pick } from "../Pick";
import { Segments } from "../Segments";
import { useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";
import { Failed, styles as rows } from "./parts";
import { TileSkeleton } from "./Waiting";

/** Within this, the time of the next text says enough without its day. */
const SOON_MS = 20 * 3_600_000;
const EVERY_DAY = FIRST_KEPT.days;

export function WrittenTile({ id }: { id: string }) {
  const t = useTranslations("shared.pages.written");
  const read = useKeptText(id);
  if (read.isError && !read.data) {
    const status = read.error instanceof ApiError ? read.error.status : 0;
    if (status === 404 || status === 403) return <Note>{t(status === 404 ? "others" : "off")}</Note>;
    return <Failed error={read.error} />;
  }
  if (!read.data) return <TileSkeleton kind="written" />;
  const { text, currency } = read.data;
  return (
    <View style={rows.rows}>
      {text.last ? (
        // What lives in it is read through the request it is the answer of (ADR-0138).
        <AnswerValues id={text.last.run_id} ask={() => undefined} asking={false} written over>
          <Markdown source={text.last.text} />
        </AnswerValues>
      ) : (
        text.writing && <Note>{t("first")}</Note>
      )}
      <Standing text={text} />
      <Foot text={text} currency={currency} />
    </View>
  );
}

/** Why nothing new comes, and what can be done about it. */
function Standing({ text }: { text: KeptText }) {
  const t = useTranslations("shared.pages");
  const refused = useRefused();
  const again = useKeptAgain(text.automation_id);
  const standing = standingOf(text);
  if (standing === "paused" || standing === "gave_up")
    return (
      <>
        <Notice>{t(standing === "paused" ? "written.paused" : "written.gaveUp")}</Notice>
        <Actions>
          <Button
            small
            kind="light"
            busy={again.isPending}
            label={t("written.goOn")}
            accessibilityHint={t("writtenInfo.again")}
            onPress={() => again.mutate("goOn", { onError: refused })}
          />
        </Actions>
      </>
    );
  if (standing === "spent") return <Notice>{t("written.spentAll")}</Notice>;
  if (standing !== "failed") return null;
  const code = `writtenInfo.why.${text.failed}`;
  return (
    <Notice tone="danger">
      {t("written.failed", { why: t.has(code) ? t(code) : t("writtenInfo.why.failed") })}
    </Notice>
  );
}

/** When it was written, when it will be again, what it cost, and the button that does it now. */
function Foot({ text, currency }: { text: KeptText; currency: string }) {
  const t = useTranslations("shared.pages.written");
  const format = useFormatter();
  const refused = useRefused();
  const again = useKeptAgain(text.automation_id);
  const soon = text.next_at ? Date.parse(text.next_at) - Date.now() < SOON_MS : false;
  const says = [
    text.writing && text.last
      ? t("writing")
      : text.last && t("written", { ago: format.relativeTime(new Date(text.last.at), Date.now()) }),
    text.state === "on" &&
      !text.writing &&
      text.next_at &&
      t("next", {
        when: format.dateTime(new Date(text.next_at), {
          ...(soon ? {} : { weekday: "short", day: "numeric", month: "short" }),
          hour: "numeric",
          minute: "2-digit",
        }),
      }),
    text.monthly_budget_micros != null &&
      t("cost", {
        spent: formatMoney(format, text.spent_micros, currency),
        cap: formatMoney(format, text.monthly_budget_micros, currency),
      }),
  ].filter(Boolean);
  return (
    <View style={own.foot}>
      <View style={own.grow}>
        <Note>{says.join(" · ")}</Note>
      </View>
      <IconButton
        icon="refresh"
        label={t("now")}
        busy={again.isPending}
        disabled={text.writing || text.state !== "on"}
        onPress={() => again.mutate("now", { onError: refused })}
      />
    </View>
  );
}

/** What the form of this widget holds: a new text, the one that is there, or another automation. */
export function useWritten(tile: PageTile | undefined, config: TileConfig) {
  const there = useKeptText(tile?.kind === "written" ? config.automation_id : undefined);
  const save = useSaveKeptText();
  const [typed, setTyped] = useState<KeptDraft>();
  const [chosen, setChosen] = useState<boolean>();
  /** Made, when the widget could not be added after it: asked again, it is not made twice. */
  const [made, setMade] = useState<string>();
  const text = there.data?.text;
  const mineAlready = text?.own === true;
  const draft = typed ?? (text && mineAlready ? draftOfKept(text) : FIRST_KEPT);
  return {
    draft,
    own: mineAlready,
    mine: !mineAlready && (chosen ?? tile !== undefined),
    setDraft: setTyped,
    setMine: setChosen,
    waiting: there.isLoading,
    /** Somebody else's: its title and its colour are all that can be changed here. */
    others: there.error instanceof ApiError && there.error.status === 404,
    error: save.error,
    saving: save.isPending,
    /** Writes it down, and gives the automation that the widget shows. */
    save: async (name: string) => {
      const saved = await save.mutateAsync({
        id: mineAlready ? text.automation_id : made,
        body: keptOf(draft, name),
      });
      setMade(saved.text.automation_id);
      return saved.text.automation_id;
    },
  };
}

/** What to write, how often and the most it may cost; or another automation, whose last answer is shown. */
export function WrittenFields({
  written,
  config,
  onChange,
}: Part & { written: ReturnType<typeof useWritten> }) {
  const t = useTranslations("shared.pages.written");
  if (written.others) return <Note>{t("others")}</Note>;
  if (written.waiting) return <TileSkeleton kind="written" />;
  return (
    <>
      {!written.own && (
        <Segments
          label={t("source")}
          value={written.mine ? "mine" : "new"}
          options={[
            { value: "new", label: t("new") },
            { value: "mine", label: t("mine") },
          ]}
          onChange={(v) => written.setMine(v === "mine")}
        />
      )}
      {written.mine ? (
        <Mine config={config} onChange={onChange} />
      ) : (
        <Draft draft={written.draft} onChange={written.setDraft} />
      )}
    </>
  );
}

function Draft({ draft, onChange }: { draft: KeptDraft; onChange: (draft: KeptDraft) => void }) {
  const t = useTranslations("shared.pages");
  const api = useApi();
  const { instance } = useApp();
  const budgets = useQuery({
    queryKey: ["billing", instance?.id, "budgets"],
    queryFn: () => unwrap(api.GET("/api/v1/budgets")),
  });
  const currency = budgets.data?.currency;
  return (
    <>
      <View style={own.field}>
        <Field
          multiline
          label={t("written.asks")}
          placeholder={t("written.asksExample")}
          maxLength={KEPT_ASKS}
          value={draft.asks}
          onChangeText={(asks) => onChange({ ...draft, asks })}
        />
        <Note>{t("written.asksAbout")}</Note>
      </View>
      <View style={own.field}>
        <Label>{t("written.every")}</Label>
        <Pick
          label={t("written.every")}
          options={[
            { value: "days", label: t("written.everyDays") },
            ...KEPT_HOURS.map((hours) => ({
              value: String(hours),
              label: t("written.everyHours", { hours }),
            })),
          ]}
          chosen={[draft.every]}
          onChange={([every]) => every && onChange({ ...draft, every })}
        />
      </View>
      {draft.every === "days" && (
        <>
          <At time={draft.time} onChange={(time) => onChange({ ...draft, time })} />
          <Days days={draft.days} onChange={(days) => onChange({ ...draft, days })} />
        </>
      )}
      <View style={own.field}>
        <Field
          label={currency ? `${t("written.cap")} (${currency})` : t("written.cap")}
          keyboardType="decimal-pad"
          value={draft.cap}
          onChangeText={(cap) => onChange({ ...draft, cap })}
        />
        <Note>{t("written.capAbout")}</Note>
      </View>
      <Note>{t("written.rules")}</Note>
    </>
  );
}

/** The time of a text. What is typed is kept once it is one; until then it is not ready. */
function At({ time, onChange }: { time: string; onChange: (time: string) => void }) {
  const t = useTranslations("shared");
  const [typed, setTyped] = useState(time);
  return (
    <>
      <Field
        label={t("pages.written.time")}
        placeholder="08:00"
        maxLength={5}
        keyboardType="numbers-and-punctuation"
        value={typed}
        onChangeText={(text) => {
          setTyped(text);
          onChange(hourIn(text) ?? "");
        }}
      />
      {typed.trim() !== "" && !hourIn(typed) && <Notice>{t("tables.notHour")}</Notice>}
    </>
  );
}

function Days({ days, onChange }: { days: KeptDraft["days"]; onChange: (days: KeptDraft["days"]) => void }) {
  const t = useTranslations("shared.pages");
  const theme = useTheme();
  return (
    <View style={own.field}>
      <Label>{t("written.days")}</Label>
      <View style={own.days}>
        {EVERY_DAY.map((d) => {
          const on = days.includes(d);
          return (
            <Pressable
              key={d}
              accessibilityRole="checkbox"
              accessibilityState={{ checked: on }}
              onPress={() => onChange(EVERY_DAY.filter((x) => (x === d ? !on : days.includes(x))))}
              style={[
                own.day,
                {
                  borderColor: on ? theme.accent : theme.line,
                  backgroundColor: on ? theme.accent : theme.surface,
                },
              ]}
            >
              <Text style={[own.dayText, { color: on ? theme.accentText : theme.text }]}>
                {t(`writtenInfo.days.${d}`)}
              </Text>
            </Pressable>
          );
        })}
      </View>
    </View>
  );
}

function Mine({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.written");
  const api = useApi();
  const { instance } = useApp();
  const all = useQuery({
    queryKey: ["automations", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/automations")),
  });
  if (all.isError) return <Failed error={all.error} />;
  if (!all.data) return <TileSkeleton kind="automations" />;
  const asking = all.data.filter((a) => a.action === "agent_run");
  return (
    <View style={own.field}>
      <Label>{t("which")}</Label>
      {asking.length === 0 ? (
        <Note>{t("whichNone")}</Note>
      ) : (
        <Pick
          label={t("whichChoose")}
          options={asking.map((a) => ({
            value: a.id,
            label: a.name,
            note: String((a.action_config as { prompt?: string }).prompt ?? "").slice(0, 120) || undefined,
          }))}
          chosen={config.automation_id ? [config.automation_id] : []}
          onChange={([id]) => onChange(id ? { automation_id: id } : {})}
        />
      )}
      <Note>{t("whichAbout")}</Note>
    </View>
  );
}

const own = StyleSheet.create({
  foot: { flexDirection: "row", alignItems: "flex-end", gap: 8 },
  grow: { flex: 1 },
  field: { gap: 6 },
  days: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  day: { borderWidth: 1, borderRadius: 18, minHeight: 36, paddingHorizontal: 13, justifyContent: "center" },
  dayText: { fontSize: 14, lineHeight: 20, fontWeight: "500" },
});
