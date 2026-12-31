/** What the message goes with besides its words: its model, its urgency, deep research, a check, its budget and its time. */
import { Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { formatMoney } from "@bragnan/client/money";
import { formatMinutes } from "@bragnan/client/requestLimits";
import { thinkingOff } from "@bragnan/client/thinking";
import { Icon, type IconName } from "../icons";
import { useTheme } from "../theme";
import {
  asBefore,
  useCurrency,
  useModels,
  useUrgentRule,
  type Accepts,
  type Change,
  type Hurries,
  type Message,
} from "./message";
import type { Pane } from "./More";
import { Text } from "@/ui/Text";
import { useRefused } from "../failure";

export function MessageChips({
  message,
  onChange,
  onOpen,
  accepts,
  hurries,
}: {
  message: Message;
  onChange: Change;
  onOpen: (pane: Pane) => void;
  accepts: Accepts;
  hurries: Hurries;
}) {
  const t = useTranslations("shared.limits.chip");
  const te = useTranslations("shared.message");
  const tm = useTranslations("shared.models");
  const tk = useTranslations("shared.thinking");
  const tu = useTranslations("shared.urgent");
  const tv = useTranslations("shared.selfCheck");
  const tg = useTranslations("shared.asGoal");
  const ta = useTranslations("shared.acceptAll");
  const tf = useTranslations("shared.fast");
  const rule = useUrgentRule();
  const format = useFormatter();
  const currency = useCurrency();
  const { choice, active, clear } = useModels(message.model);
  const say = useRefused();
  const { budgetMicros, minutes, research, thinking, urgent, check, goal } = message.options;
  // The model was changed since, and cannot think as chosen.
  const lost = thinking && thinkingOff(choice, message.model, thinking);
  const amount = budgetMicros !== null && currency ? formatMoney(format, budgetMicros, currency) : null;
  const time = minutes !== null ? formatMinutes(format, minutes) : null;
  const budget =
    amount && time
      ? t("both", { amount, time })
      : amount
        ? t("amount", { amount })
        : time
          ? t("time", { time })
          : null;
  if (
    !message.edits &&
    !accepts.on &&
    !hurries.on &&
    !active &&
    !urgent &&
    !research &&
    !check &&
    !goal &&
    !thinking &&
    !budget
  )
    return null;
  const refused = active?.kind === "kept" ? active.refused : null;
  const about =
    active?.kind === "next"
      ? tm("chip.next")
      : refused
        ? tm(active?.kind === "kept" && active.hereOnly ? "chip.notHere" : "chip.refused")
        : tm("chip.kept");
  return (
    <View style={styles.chips}>
      {message.edits && (
        <Chip
          icon="pencil"
          label={te("editing")}
          name={`${te("editing")}. ${te("editAbout")}`}
          remove={te("editLeave")}
          onRemove={() => onChange(asBefore)}
        />
      )}
      {accepts.on && (
        <Chip
          icon="acceptAll"
          label={ta("chip")}
          name={`${ta("chip")}: ${ta("about")}`}
          remove={ta("remove")}
          onOpen={() => onOpen("more")}
          onRemove={() => accepts.set(false)}
        />
      )}
      {hurries.on && (
        <Chip
          icon="fast"
          label={tf("title")}
          name={`${tf("title")}: ${tf("about")}`}
          remove={tf("remove")}
          onOpen={() => onOpen("more")}
          onRemove={() => hurries.set(false)}
        />
      )}
      {active && (
        <Chip
          icon="model"
          label={active.model}
          name={tm("chip.label", { model: active.model, about })}
          crossed={!!refused}
          remove={tm("useSettings")}
          onOpen={() => onOpen("model")}
          onRemove={() =>
            active.kind === "next"
              ? onChange((m) => ({ ...m, model: null }))
              : clear.mutate(undefined, { onError: say })
          }
        />
      )}
      {urgent && (
        <Chip
          icon="urgent"
          label={tu("title")}
          name={`${tu("title")}: ${tu(`hint.${rule ?? "all"}`)}`}
          remove={tu("remove")}
          onOpen={() => onOpen("more")}
          onRemove={() => onChange((m) => ({ ...m, options: { ...m.options, urgent: false } }))}
        />
      )}
      {research && (
        <Chip
          icon="research"
          label={t("research")}
          name={`${t("research")}: ${t("researchAbout")}`}
          remove={t("researchRemove")}
          onOpen={() => onOpen("more")}
          onRemove={() => onChange((m) => ({ ...m, options: { ...m.options, research: false } }))}
        />
      )}
      {goal && (
        <Chip
          icon="goal"
          label={tg("title")}
          name={`${tg("title")}: ${tg("hint")}`}
          remove={tg("remove")}
          onOpen={() => onOpen("more")}
          onRemove={() => onChange((m) => ({ ...m, options: { ...m.options, goal: false } }))}
        />
      )}
      {check && (
        <Chip
          icon="checked"
          label={tv("title")}
          name={`${tv("title")}: ${tv("hint")}`}
          remove={tv("remove")}
          onOpen={() => onOpen("more")}
          onRemove={() => onChange((m) => ({ ...m, options: { ...m.options, check: false } }))}
        />
      )}
      {thinking && (
        <Chip
          icon="thinking"
          label={tk(`${thinking}.chip`)}
          name={`${tk(`${thinking}.chip`)}: ${tk(lost ? `off.${lost}` : `${thinking}.about`)}`}
          crossed={!!lost}
          remove={tk("remove")}
          onOpen={() => onOpen("thinking")}
          onRemove={() => onChange((m) => ({ ...m, options: { ...m.options, thinking: null } }))}
        />
      )}
      {budget && (
        <Chip
          icon="budget"
          label={budget}
          name={`${budget}: ${t("budgetAbout")}`}
          remove={t("budgetRemove")}
          onOpen={() => onOpen("budget")}
          onRemove={() =>
            onChange((m) => ({ ...m, options: { ...m.options, budgetMicros: null, minutes: null } }))
          }
        />
      )}
    </View>
  );
}

function Chip({
  icon,
  label,
  name,
  crossed,
  remove,
  onOpen,
  onRemove,
}: {
  icon: IconName;
  label: string;
  /** The same with what it means, for a screen reader. */
  name: string;
  crossed?: boolean;
  remove: string;
  /** None when there is nothing to change in it. */
  onOpen?: () => void;
  onRemove: () => void;
}) {
  const theme = useTheme();
  const color = crossed ? theme.warn : theme.accent;
  return (
    <View style={[styles.chip, { borderColor: color }]}>
      <Pressable
        accessibilityRole={onOpen ? "button" : "text"}
        accessibilityLabel={name}
        disabled={!onOpen}
        hitSlop={6}
        onPress={onOpen}
        style={styles.open}
      >
        <Icon name={icon} size={16} color={color} />
        <Text numberOfLines={1} style={[styles.label, { color }, crossed && styles.crossed]}>
          {label}
        </Text>
      </Pressable>
      <Pressable accessibilityRole="button" accessibilityLabel={remove} hitSlop={8} onPress={onRemove}>
        <Icon name="close" size={14} color={color} />
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  chips: { flexDirection: "row", flexWrap: "wrap", gap: 6, paddingHorizontal: 5, paddingBottom: 2 },
  chip: {
    maxWidth: "100%",
    minHeight: 32,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    borderWidth: 1,
    borderRadius: 16,
    paddingHorizontal: 11,
  },
  open: { flexShrink: 1, flexDirection: "row", alignItems: "center", gap: 6 },
  label: { flexShrink: 1, fontSize: 13, fontWeight: "600" },
  crossed: { textDecorationLine: "line-through" },
});
