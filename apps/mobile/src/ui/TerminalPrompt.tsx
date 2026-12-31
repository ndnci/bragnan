/**
 * The terminal of the server before its shell (ADR-0284): it asks for the code itself, on a line of its own, as on the web
 * (TerminalPrompt.tsx). While the code before is still good, a press is enough.
 */
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Pressable, ScrollView, StyleSheet } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { DIGITS, lasting, type TerminalEnd } from "@bragnan/client/serverTerminal";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useApi } from "@/state";
import { useFailure } from "@/ui/failure";
import { Text, TextInput } from "@/ui/Text";

const TONES = { quiet: "#a3abba", ok: "#8fdcb4", warn: "#f2cd7c", bad: "#ff9d9d", plain: "#e6e9ef" } as const;

export function TerminalPrompt({
  about,
  ended,
  onOpen,
}: {
  about: Schemas["ServerTerminal"];
  ended?: TerminalEnd;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("shared.serverTerminal");
  const api = useApi();
  const failure = useFailure();
  const format = useFormatter();
  const qc = useQueryClient();
  const field = useRef<TextInput>(null);
  const [code, setCode] = useState("");
  const [wrong, setWrong] = useState<string | null>(null);
  const waits = about.wait > 0;
  const trusted = about.trusted > 0;
  const time = (minutes: number) => {
    const { value, unit } = lasting(minutes);
    return format.number(value, { style: "unit", unit, unitDisplay: "long" });
  };
  const open = useMutation({
    mutationFn: (typed: string) =>
      unwrap(api.POST("/api/v1/admin/terminal", { body: { code: typed || undefined, cols: 40, rows: 24 } })),
    onSuccess: ({ id }) => onOpen(id),
    onError: (e, typed) => {
      setCode("");
      if (typed && e instanceof ApiError && e.fields.some((f) => f.field === "code")) setWrong(typed);
    },
    // Too many wrong codes, or one that is good for a while: the screen says so.
    onSettled: () => qc.invalidateQueries({ queryKey: ["server-terminal"] }),
  });
  const ask = (typed: string) => {
    if (open.isPending) return;
    setWrong(null);
    open.mutate(typed);
  };
  // The field was off while the code was checked.
  useEffect(() => {
    if (wrong) field.current?.focus();
  }, [wrong]);
  const said = () => {
    const e = open.error;
    if (!e || (e instanceof ApiError && e.fields.some((f) => f.field === "code"))) return null;
    if (e instanceof ApiError && e.status === 429) return t("waitLater");
    if (e instanceof ApiError && e.fields.some((f) => f.code === "too_many")) return t("tooMany");
    return failure(e);
  };
  const problem = waits ? t("wait", { minutes: Math.ceil(about.wait / 60) }) : said();
  const line = (tone: keyof typeof TONES, text: string, alert = false) => (
    <Text accessibilityRole={alert ? "alert" : undefined} style={[styles.line, { color: TONES[tone] }]}>
      {text}
    </Text>
  );

  return (
    <ScrollView
      style={styles.surface}
      contentContainerStyle={styles.lines}
      keyboardShouldPersistTaps="handled"
    >
      {line("quiet", t("intro"))}
      {line("quiet", t("rules"))}
      {ended && line(ended === "left" || ended === "closed" ? "ok" : "warn", t(`ended.${ended}`))}
      {wrong && line("plain", `${t("code")}: ${wrong}`)}
      {wrong && line("bad", t("wrong"), true)}
      {problem && line("bad", problem, true)}
      {waits ? null : open.isPending ? (
        line("plain", t("opening"))
      ) : trusted ? (
        <>
          {line("quiet", t("trusted", { time: time(Math.ceil(about.trusted / 60)) }))}
          <Pressable
            accessibilityRole="button"
            onPress={() => ask("")}
            style={({ pressed }) => [styles.press, pressed && styles.pressed]}
          >
            <Text style={[styles.line, { color: TONES.plain }]}>{`${t("press")} \u25ae`}</Text>
          </Pressable>
        </>
      ) : (
        <>
          {line(
            "quiet",
            about.code_minutes > 0
              ? `${t("codeAbout")} ${t("goodFor", { time: time(about.code_minutes) })}`
              : t("codeAbout"),
          )}
          <Pressable accessible={false} onPress={() => field.current?.focus()} style={styles.asks}>
            <Text style={[styles.line, { color: TONES.plain }]}>{`${t("code")}:`}</Text>
            <TextInput
              ref={field}
              autoFocus
              accessibilityLabel={t("code")}
              value={code}
              onChangeText={(v) => {
                const typed = v.replace(/\D/g, "").slice(0, DIGITS);
                setCode(typed);
                // The last digit is enough.
                if (typed.length === DIGITS) ask(typed);
              }}
              keyboardType="number-pad"
              autoComplete="one-time-code"
              textContentType="oneTimeCode"
              cursorColor={TONES.plain}
              selectionColor={TONES.plain}
              style={[styles.line, styles.field]}
            />
          </Pressable>
        </>
      )}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  // The same dark, in both themes, as the shell that follows.
  surface: { flex: 1, borderRadius: 12, backgroundColor: "#10141b" },
  lines: { flexGrow: 1, gap: 12, padding: 12 },
  line: { fontFamily: "monospace", fontSize: 14, lineHeight: 21 },
  asks: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 8, minHeight: 44 },
  field: { minWidth: 90, paddingVertical: 8, color: "#ffffff" },
  press: { minHeight: 44, justifyContent: "center" },
  pressed: { opacity: 0.6 },
});
