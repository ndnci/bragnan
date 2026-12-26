/** What one request may spend and how long it may work (ADR-0098), before or after it is sent. */
import { useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { MICROS, toMicros } from "@bragnan/client/money";
import { DURATIONS, formatMinutes, type RequestOptions } from "@bragnan/client/requestLimits";
import { Button, Field, Label, Note, Notice } from "../kit";
import { useTheme } from "../theme";
import { useCurrency } from "./message";
import { Text } from "@/ui/Text";

export type Limits = Pick<RequestOptions, "budgetMicros" | "minutes">;

export function LimitsForm({
  initial,
  busy,
  onSubmit,
}: {
  initial: Limits;
  busy?: boolean;
  onSubmit: (limits: Limits) => void;
}) {
  const t = useTranslations("shared.limits");
  const theme = useTheme();
  const format = useFormatter();
  const currency = useCurrency();
  const [amount, setAmount] = useState(
    initial.budgetMicros === null ? "" : String(initial.budgetMicros / MICROS),
  );
  const [minutes, setMinutes] = useState(initial.minutes);
  const [wrong, setWrong] = useState(false);
  // A time given another way (the API) stays a choice.
  const times = [...new Set([...DURATIONS, ...(initial.minutes === null ? [] : [initial.minutes])])].sort(
    (a, b) => a - b,
  );
  const save = () => {
    const micros = amount.trim() ? toMicros(amount) : null;
    if (amount.trim() && !micros) return setWrong(true);
    onSubmit({ budgetMicros: micros, minutes });
  };
  return (
    <>
      <ScrollView keyboardShouldPersistTaps="handled" style={styles.body} contentContainerStyle={styles.form}>
        <Note>{t("help")}</Note>
        <Field
          label={currency ? t("amountIn", { currency }) : t("amount")}
          placeholder={t("noBudget")}
          value={amount}
          onChangeText={(v) => {
            setAmount(v);
            setWrong(false);
          }}
          inputMode="decimal"
        />
        {wrong ? <Notice tone="danger">{t("invalidAmount")}</Notice> : <Note>{t("amountHelp")}</Note>}
        <Label>{t("time")}</Label>
        <View accessibilityRole="radiogroup" accessibilityLabel={t("time")} style={styles.times}>
          {[null, ...times].map((m) => {
            const on = m === minutes;
            return (
              <Pressable
                key={m}
                accessibilityRole="radio"
                accessibilityState={{ checked: on }}
                onPress={() => setMinutes(m)}
                style={[
                  styles.time,
                  {
                    borderColor: on ? theme.accent : theme.line,
                    backgroundColor: on ? theme.accent : theme.bg,
                  },
                ]}
              >
                <Text style={{ fontSize: 14, color: on ? theme.accentText : theme.text }}>
                  {m === null ? t("noTime") : formatMinutes(format, m)}
                </Text>
              </Pressable>
            );
          })}
        </View>
        <Note>{t("timeHelp")}</Note>
      </ScrollView>
      <Button label={t("save")} busy={busy} onPress={save} />
    </>
  );
}

const styles = StyleSheet.create({
  body: { flexGrow: 0, flexShrink: 1 },
  form: { gap: 8 },
  times: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  time: { minHeight: 38, justifyContent: "center", borderWidth: 1, borderRadius: 19, paddingHorizontal: 14 },
});
