/**
 * What the paperclip opens, the files to add, and what the "+" opens, what the request is given (deep
 * research, a check of its answer, how much it thinks, its urgency, a budget, a model) and keeping that for the next ones,
 * in the order of the web.
 * One sheet whose content changes: a phone does not open a second one over the first.
 */
import { useRef, useState } from "react";
import { Alert, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { currentKey, groupModels, modelKey } from "@bragnan/client/modelChoice";
import { asUsual, NO_OPTIONS, sameUsual, withOption } from "@bragnan/client/requestLimits";
import { fold } from "@bragnan/client/table";
import { offersThinking, THINKING, thinkingOff } from "@bragnan/client/thinking";
import { Icon, type IconName } from "../icons";
import { Actions, Button, Field, Note, Notice, Toggle } from "../kit";
import { SEARCH_FROM } from "../Pick";
import { Sheet } from "../Sheet";
import { usePreferences } from "@/layout";
import { useFailure } from "../failure";
import { useTheme } from "../theme";
import { LimitsForm } from "./LimitsForm";
import {
  useFeature,
  useMay,
  useModels,
  useUrgentRule,
  useUsual,
  type Accepts,
  type Change,
  type Hurries,
  type Message,
} from "./message";
import { Text } from "@/ui/Text";

export type Pane = "attach" | "more" | "thinking" | "model" | "budget";

export function More({
  pane,
  onPane,
  message,
  together,
  onChange,
  accepts,
  hurries,
  kept,
  onPhotos,
  onCamera,
  onScan,
  onFiles,
}: {
  /** What it shows; null when it is closed. */
  pane: Pane | null;
  onPane: (pane: Pane | null) => void;
  message: Message;
  /** Everybody in a shared space reads it: a goal is one person's. */
  together: boolean;
  onChange: Change;
  accepts: Accepts;
  hurries: Hurries;
  /** Whether everything would be accepted in the next conversations too, if what is chosen here is kept for them. */
  kept: boolean;
  onPhotos: () => void;
  onCamera: () => void;
  /** Photographs a paper document, page by page. */
  onScan: () => void;
  onFiles: () => void;
}) {
  const t = useTranslations("chat");
  const tf = useTranslations("files");
  const tp = useTranslations("pick");
  const ts = useTranslations("shared.composer");
  const tk = useTranslations("shared.thinking");
  const tu = useTranslations("shared.urgent");
  const tv = useTranslations("shared.selfCheck");
  const tg = useTranslations("shared.asGoal");
  const ta = useTranslations("shared.acceptAll");
  const tfa = useTranslations("shared.fast");
  const mayResearch = useMay("deep_research");
  const checks = useFeature("self_check");
  const goals = useFeature("goals");
  const mayGoOn = useMay("automations");
  const urgent = useUrgentRule();
  const { choice } = useModels(message.model);
  const tus = useTranslations("shared.usual");
  const failure = useFailure();
  const usual = useUsual();
  const { save } = usePreferences();
  const keepable = { ...message.options, acceptAll: kept };
  const none = sameUsual(keepable, NO_OPTIONS);
  // Its content stays while it goes down.
  const [shown, setShown] = useState<Pane>("more");
  if (pane && pane !== shown) setShown(pane);
  const close = () => onPane(null);
  /** The phone's own pickers open once the sheet is gone. */
  const after = useRef<(() => void) | null>(null);
  const pick = (open: () => void) => () => {
    after.current = open;
    close();
  };
  const { options } = message;
  const choiceOff = !choice
    ? ts("modelLoading")
    : choice.allowed
      ? null
      : ts(choice.off_by === "workspace" ? "modelOffHere" : "modelOffInstance");
  const thinkingClosed = thinkingOff(choice, message.model);
  const title = {
    attach: ts("attach"),
    more: ts("more"),
    thinking: tk("title"),
    model: ts("model"),
    budget: ts("budget"),
  }[shown];
  return (
    <Sheet
      // The models and the limits have a list of their own, under what stays in place.
      scrolls={shown !== "model" && shown !== "budget"}
      open={pane !== null}
      title={title}
      close={tp("close")}
      onClose={close}
      onGone={() => {
        after.current?.();
        after.current = null;
      }}
    >
      {shown === "attach" && (
        <View style={styles.tiles}>
          <Tile icon="photo" label={t("photos")} onPress={pick(onPhotos)} />
          <Tile icon="camera" label={t("camera")} onPress={pick(onCamera)} />
          <Tile icon="scan" label={t("scan")} onPress={pick(onScan)} />
          <Tile icon="files" label={tf("root")} onPress={pick(onFiles)} />
        </View>
      )}
      {shown === "more" && (
        <>
          {/* On at any moment, also while a request works or waits: it is the conversation's, not the message's. */}
          {accepts.offered && (
            <Line
              icon="acceptAll"
              label={ta("title")}
              hint={accepts.shared ? ta("shared") : ta("hint")}
              toggle
              on={accepts.on}
              off={accepts.shared}
              onPress={() => accepts.set(!accepts.on)}
            />
          )}
          {hurries.offered && (
            <Line
              icon="fast"
              label={tfa("title")}
              hint={tfa(hurries.now ? "now" : "hint")}
              toggle
              on={hurries.on}
              onPress={() => hurries.set(!hurries.on)}
            />
          )}
          <Line
            icon="research"
            label={ts("research")}
            hint={mayResearch ? ts("researchHint") : ts("researchOff")}
            on={options.research}
            off={!mayResearch}
            onPress={() => {
              onChange((m) => ({ ...m, options: withOption(m.options, { research: !m.options.research }) }));
              close();
            }}
          />
          {goals && !message.edits && (
            <Line
              icon="goal"
              label={tg("title")}
              hint={together ? tg("space") : mayGoOn ? tg("hint") : tg("role")}
              on={options.goal}
              off={together || !mayGoOn}
              onPress={() => {
                onChange((m) => ({ ...m, options: withOption(m.options, { goal: !m.options.goal }) }));
                close();
              }}
            />
          )}
          {checks && (
            <Line
              icon="checked"
              label={tv("title")}
              hint={tv("hint")}
              on={options.check}
              onPress={() => {
                onChange((m) => ({ ...m, options: withOption(m.options, { check: !m.options.check }) }));
                close();
              }}
            />
          )}
          {offersThinking(choice) && (
            <Line
              icon="thinking"
              label={tk("title")}
              hint={thinkingClosed ? tk(`off.${thinkingClosed}`) : tk(`${options.thinking ?? "auto"}.name`)}
              on={options.thinking !== null}
              off={thinkingClosed !== null}
              onPress={() => onPane("thinking")}
            />
          )}
          {urgent && (
            <Line
              icon="urgent"
              label={tu("title")}
              hint={tu(`hint.${urgent}`)}
              on={options.urgent}
              off={urgent === "off"}
              onPress={() => {
                onChange((m) => ({ ...m, options: { ...m.options, urgent: !m.options.urgent } }));
                close();
              }}
            />
          )}
          <Line
            icon="budget"
            label={ts("budget")}
            on={options.budgetMicros !== null || options.minutes !== null}
            onPress={() => onPane("budget")}
          />
          <Line
            icon="model"
            label={ts("model")}
            hint={choiceOff}
            off={choiceOff !== null}
            on={message.model !== null || !!choice?.kept}
            onPress={() => onPane("model")}
          />
          {!message.edits && !sameUsual(keepable, usual) && (
            <Line
              icon="pin"
              label={tus(none ? "keepNone" : "keep")}
              hint={tus(
                none
                  ? "keepNoneHint"
                  : kept
                    ? "keepAcceptHint"
                    : options.research
                      ? "keepResearchHint"
                      : "keepHint",
              )}
              on={false}
              onPress={() => {
                save.mutate(asUsual(keepable), {
                  onError: (e) => Alert.alert(ts("more"), failure(e, String(e))),
                });
                close();
              }}
            />
          )}
        </>
      )}
      {shown === "thinking" && (
        <>
          <Note>{tk("intro")}</Note>
          {[null, ...THINKING].map((how) => {
            const off = how && thinkingOff(choice, message.model, how);
            return (
              <Line
                key={how ?? "auto"}
                label={tk(`${how ?? "auto"}.name`)}
                hint={off ? tk(`off.${off}`) : tk(`${how ?? "auto"}.about`)}
                on={options.thinking === how}
                off={Boolean(off)}
                onPress={() => {
                  onChange((m) => ({ ...m, options: withOption(m.options, { thinking: how }) }));
                  close();
                }}
              />
            );
          })}
        </>
      )}
      {shown === "model" && <Models message={message} onChange={onChange} onDone={close} />}
      {shown === "budget" && (
        <LimitsForm
          initial={options}
          onSubmit={(l) => {
            onChange((m) => ({ ...m, options: { ...m.options, ...l } }));
            close();
          }}
        />
      )}
    </Sheet>
  );
}

export function Tile({ icon, label, onPress }: { icon: IconName; label: string; onPress: () => void }) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      onPress={onPress}
      style={({ pressed }) => [
        styles.tile,
        { backgroundColor: theme.bg, borderColor: theme.line, opacity: pressed ? 0.7 : 1 },
      ]}
    >
      <Icon name={icon} size={26} color={theme.accent} />
      <Text numberOfLines={2} style={[styles.tileText, { color: theme.text }]}>
        {label}
      </Text>
    </Pressable>
  );
}

function Line({
  icon,
  label,
  hint,
  on,
  toggle = false,
  off = false,
  onPress,
}: {
  icon?: IconName;
  label: string;
  hint?: string | null;
  on: boolean;
  /** A switch, and not something chosen for the message. */
  toggle?: boolean;
  off?: boolean;
  onPress: () => void;
}) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole={toggle ? "switch" : "button"}
      accessibilityLabel={hint ? `${label}. ${hint}` : label}
      accessibilityState={toggle ? { disabled: off, checked: on } : { disabled: off, selected: on }}
      disabled={off}
      onPress={onPress}
      style={({ pressed }) => [styles.line, { opacity: pressed ? 0.7 : 1 }]}
    >
      {icon && <Icon name={icon} size={24} color={off ? theme.muted : theme.accent} />}
      <View style={styles.fill}>
        <Text style={[styles.name, { color: off ? theme.muted : theme.text }]}>{label}</Text>
        {hint && <Note>{hint}</Note>}
      </View>
      {toggle ? (
        // The line is what is pressed and read; this only shows it.
        <View
          pointerEvents="none"
          accessibilityElementsHidden
          importantForAccessibility="no-hide-descendants"
        >
          <Toggle label={label} value={on} disabled={off} onChange={onPress} />
        </View>
      ) : (
        on && <Icon name="check" size={20} color={theme.accent} />
      )}
    </Pressable>
  );
}

/** The model for the message being written, or for every message until changed (ADR-0076). */
function Models({ message, onChange, onDone }: { message: Message; onChange: Change; onDone: () => void }) {
  const t = useTranslations("shared.models");
  const tp = useTranslations("pick");
  const tc = useTranslations("common");
  const theme = useTheme();
  const { choice, active, keep, clear } = useModels(message.model);
  const current = currentKey(message.model, choice?.kept);
  const [picked, setPicked] = useState(current);
  const [search, setSearch] = useState("");
  const models = choice?.models ?? [];
  const words = fold(search).split(/\s+/).filter(Boolean);
  const found = models.filter((m) => words.every((w) => fold(`${m.provider_label} ${m.model}`).includes(w)));
  const selected = models.find((m) => modelKey(m) === picked);
  const next = (model: Message["model"]) => onChange((m) => ({ ...m, model }));
  const format = useFormatter();
  /** The day its service stops a model, or stopped it. */
  const ends = (day: string) => {
    const at = new Date(`${day}T00:00:00Z`);
    const date = format.dateTime(at, { dateStyle: "long", timeZone: "UTC" });
    return t(at.getTime() > Date.now() ? "ends" : "ended", { date });
  };
  return (
    <>
      <Note>{t(models.length === 0 ? "none" : choice?.failover ? "introFailover" : "intro")}</Note>
      {models.length >= SEARCH_FROM && <Field label={tp("search")} value={search} onChangeText={setSearch} />}
      <ScrollView keyboardShouldPersistTaps="handled" accessibilityRole="radiogroup" style={styles.list}>
        {groupModels(found).map((g) => (
          <View key={g.provider_id}>
            <Text style={[styles.group, { color: theme.muted }]}>{g.label}</Text>
            {g.models.map((m) => {
              const on = modelKey(m) === picked;
              return (
                <Pressable
                  key={m.model}
                  accessibilityRole="radio"
                  accessibilityState={{ checked: on }}
                  onPress={() => setPicked(modelKey(m))}
                  style={[styles.model, { borderColor: theme.line }]}
                >
                  <View style={styles.fill}>
                    <Text style={[styles.name, { color: on ? theme.accent : theme.text }]}>{m.model}</Text>
                    {modelKey(m) === current && <Note>{t("currentInfo")}</Note>}
                    {m.sees != null && <Note>{t(m.sees ? "readsPictures" : "textOnly")}</Note>}
                    {m.ends && <Note>{ends(m.ends)}</Note>}
                  </View>
                  {on && <Icon name="check" size={20} color={theme.accent} />}
                </Pressable>
              );
            })}
          </View>
        ))}
        {models.length > 0 && found.length === 0 && <Note>{tp("nothing")}</Note>}
      </ScrollView>
      {(keep.isError || clear.isError) && <Notice tone="danger">{tc("error")}</Notice>}
      <Actions
        end
        start={
          active && (
            <Button
              small
              kind="quiet"
              label={t("useSettings")}
              busy={clear.isPending}
              onPress={() => {
                next(null);
                if (!choice?.kept) return onDone();
                clear.mutate(undefined, { onSuccess: onDone });
              }}
            />
          )
        }
      >
        {models.length > 0 && (
          <>
            <Button
              small
              kind="neutral"
              label={t("forNext")}
              disabled={!selected}
              onPress={() => {
                if (!selected) return;
                const { provider_id, provider_label, model } = selected;
                next({ provider_id, provider_label, model });
                onDone();
              }}
            />
            <Button
              small
              label={t("forAll")}
              disabled={!selected}
              busy={keep.isPending}
              onPress={() => {
                if (!selected) return;
                const { provider_id, model } = selected;
                keep.mutate({ provider_id, model }, { onSuccess: () => (next(null), onDone()) });
              }}
            />
          </>
        )}
      </Actions>
    </>
  );
}

const styles = StyleSheet.create({
  tiles: { flexDirection: "row", gap: 10, marginBottom: 6 },
  tile: {
    flex: 1,
    minHeight: 84,
    borderWidth: 1,
    borderRadius: 18,
    alignItems: "center",
    justifyContent: "center",
    gap: 8,
    paddingHorizontal: 6,
  },
  tileText: { fontSize: 14, fontWeight: "600" },
  line: { minHeight: 52, flexDirection: "row", alignItems: "center", gap: 14, paddingVertical: 6 },
  fill: { flex: 1 },
  name: { fontSize: 16, lineHeight: 22 },
  list: { flexGrow: 0, flexShrink: 1 },
  group: { fontSize: 13, fontWeight: "600", paddingTop: 10, paddingBottom: 2 },
  model: {
    minHeight: 48,
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    paddingVertical: 8,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
});
