/** An import under way, then what it brought: its steps, what is there against what was expected, and the rest. */
import { StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { cardsOfReport, progressOf, programsOf } from "@bragnan/client/imports";
import type { Schemas } from "@bragnan/sdk";
import { Icon } from "../icons";
import { Button, Card, Label, Note, Notice, Title } from "../kit";
import { mix, useTheme } from "../theme";
import { ImportCards } from "./Cards";
import { Programs } from "./LookedAt";
import { Text } from "@/ui/Text";

type Item = Schemas["AgentImport"];
type Part = Schemas["AgentImportPart"];

export function After({
  item,
  starting,
  onRetry,
  onAlso,
}: {
  item: Item;
  starting: boolean;
  onRetry: () => void;
  onAlso: (part: Part) => void;
}) {
  const t = useTranslations("shared.imports");
  const tc = useTranslations("common");
  const format = useFormatter();
  const platform = t(`platforms.${item.platform}`);
  const running = item.status === "running";
  const failed = item.status === "failed";
  const r = item.report;
  return (
    <>
      <Title>
        {running
          ? t("steps.title", { platform })
          : failed
            ? t("steps.titleFailed", { platform })
            : t("report.title", { platform })}
      </Title>
      {(running || failed) && item.steps.length > 0 && <Steps item={item} />}
      {running && <Note>{t("steps.closable")}</Note>}
      {failed && (
        <>
          <Notice tone="danger">{t(item.archive_bytes == null ? "report.failed" : "steps.failed")}</Notice>
          {item.archive_bytes != null && <Button label={tc("retry")} busy={starting} onPress={onRetry} />}
        </>
      )}
      {item.undo_error && <Notice tone="danger">{t("undo.failed")}</Notice>}
      {item.status === "done" && r && (
        <>
          {r.check && <Counted check={r.check} some={r.left_out.length > 0} />}
          <ImportCards done cards={cardsOfReport(item)} />
          {r.automations > 0 && <Note>{t("report.paused", { count: r.automations })}</Note>}
          {r.automations_by_hand > 0 && <Note>{t("report.byHand", { count: r.automations_by_hand })}</Note>}
          {r.files_known > 0 && <Note>{t("report.filesKnown", { count: r.files_known })}</Note>}
          <Programs programs={programsOf(r)} about={t("report.programs")} />
          {r.left_out.length > 0 && (
            <Card>
              <Label>{t("report.left.title")}</Label>
              <Note>{t(item.archive_bytes == null ? "report.left.gone" : "report.left.hint")}</Note>
              {r.left_out.map((l) => {
                const name = t(`cards.names.${l.part}`);
                return (
                  <View key={l.part} style={styles.left}>
                    <View style={styles.fill}>
                      <Label>{`${name} · ${format.number(l.count)}`}</Label>
                    </View>
                    {item.archive_bytes != null && (
                      <Button
                        small
                        kind="plain"
                        label={t("report.left.run")}
                        accessibilityLabel={`${t("report.left.run")}: ${name}`}
                        disabled={starting}
                        onPress={() => onAlso(l.part)}
                      />
                    )}
                  </View>
                );
              })}
            </Card>
          )}
        </>
      )}
      {(item.digest.status === "running" || item.digest.status === "paused") && (
        <Card>
          <Label>{t("digest.title")}</Label>
          <Bar
            part={item.digest.total > 0 ? item.digest.done / item.digest.total : 0}
            label={t("digest.progress")}
          />
          <Note>
            {`${t(`digest.status.${item.digest.status}`)} · ${t("digest.count", {
              done: format.number(item.digest.done),
              total: format.number(item.digest.total),
            })}`}
          </Note>
        </Card>
      )}
    </>
  );
}

function Bar({ part, label, tone }: { part: number; label: string; tone?: string }) {
  const theme = useTheme();
  const now = Math.round(part * 100);
  return (
    <View
      accessible
      accessibilityRole="progressbar"
      accessibilityLabel={label}
      accessibilityValue={{ min: 0, max: 100, now }}
      style={[styles.bar, { backgroundColor: theme.line }]}
    >
      <View style={[styles.full, { width: `${now}%`, backgroundColor: tone ?? theme.accent }]} />
    </View>
  );
}

/** One under the other, each with what it has done. */
function Steps({ item }: { item: Item }) {
  const t = useTranslations("shared.imports.steps");
  const theme = useTheme();
  const format = useFormatter();
  const line = (s: Item["steps"][number]) => {
    if (s.state === "failed") return t("stoppedHere");
    if (s.id === "check") return t("checkHint");
    if (s.total === 0) return s.state === "waiting" ? null : t("nothing");
    return t("of", {
      done: format.number(s.state === "done" ? Math.max(s.done, s.total) : s.done),
      total: format.number(s.total),
    });
  };
  return (
    <Card>
      <Bar
        part={progressOf(item.steps)}
        label={t("progress")}
        tone={item.status === "failed" ? theme.danger : undefined}
      />
      {item.steps.map((s) => {
        const tone =
          s.state === "failed"
            ? theme.danger
            : s.state === "done"
              ? theme.ok
              : s.state === "running"
                ? theme.accent
                : theme.muted;
        const said = line(s);
        return (
          <View key={s.id} accessible style={styles.step}>
            <View
              style={[styles.mark, { borderColor: tone, backgroundColor: mix(tone, theme.surface, 0.12) }]}
            >
              {s.state === "done" && <Icon name="check" color={tone} size={16} width={2.5} />}
              {s.state === "failed" && <Icon name="close" color={tone} size={16} width={2.5} />}
              {s.state === "running" && <View style={[styles.dot, { backgroundColor: tone }]} />}
            </View>
            <View style={styles.fill}>
              <Text
                style={{
                  color: s.state === "waiting" ? theme.muted : theme.text,
                  fontSize: 15,
                  fontWeight: s.state === "running" ? "600" : "400",
                }}
              >
                {t(`names.${s.id}`)}
              </Text>
              {said && <Note>{said}</Note>}
            </View>
          </View>
        );
      })}
    </Card>
  );
}

function Counted({ check, some }: { check: Schemas["AgentImportCheck"]; some: boolean }) {
  const t = useTranslations("shared.imports.check");
  const theme = useTheme();
  const format = useFormatter();
  const tone = check.whole ? theme.ok : theme.warn;
  return (
    <Card style={{ borderColor: tone, backgroundColor: mix(tone, theme.surface, 0.08) }}>
      <View style={styles.step}>
        <Icon name={check.whole ? "check" : "alert"} color={tone} size={20} />
        <View style={styles.fill}>
          <Text style={{ color: theme.text, fontSize: 16, fontWeight: "600" }}>
            {t(!check.whole ? "missing" : some ? "chosen" : "whole")}
          </Text>
        </View>
      </View>
      {check.lines
        .filter((l) => l.expected > 0)
        .map((l) => (
          <Note key={l.what} strong={l.there < l.expected}>
            {t("line", {
              what: t(`what.${l.what}`),
              there: format.number(l.there),
              expected: format.number(l.expected),
            })}
          </Note>
        ))}
      {!check.whole && <Note>{t("missingHint")}</Note>}
    </Card>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1, gap: 2 },
  left: { flexDirection: "row", alignItems: "center", gap: 10, minHeight: 40 },
  bar: { height: 8, borderRadius: 4, overflow: "hidden" },
  full: { height: 8, borderRadius: 4 },
  step: { flexDirection: "row", alignItems: "center", gap: 12, minHeight: 40 },
  mark: {
    width: 30,
    height: 30,
    borderWidth: 1.5,
    borderRadius: 15,
    alignItems: "center",
    justifyContent: "center",
  },
  dot: { width: 10, height: 10, borderRadius: 5 },
});
