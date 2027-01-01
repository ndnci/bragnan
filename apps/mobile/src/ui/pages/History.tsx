/** What a page was before each change, and the way back (ADR-0291), as on the web. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { changesOf } from "@bragnan/client/pages";
import { isOwn, useGoBack, usePageVersions, type Page, type PageVersion } from "@/pages";
import { useFailure } from "../failure";
import { Button, Note, Notice, Screen } from "../kit";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { behindPath } from "./Behind";
import { Miniature } from "./looks";

function useDid() {
  const t = useTranslations("shared.pages.history.did");
  const locale = useLocale();
  return (v: PageVersion) =>
    v.going_back
      ? t("back")
      : new Intl.ListFormat(locale, { type: "unit", style: "short" }).format(
          changesOf(v.change).map(([what, count]) => (what === "looks" ? t("looks") : t(what, { count }))),
        );
}

export function History({ page }: { page: Page }) {
  const t = useTranslations("shared.pages.history");
  const theme = useTheme();
  const failure = useFailure();
  const format = useFormatter();
  const versions = usePageVersions(page.id);
  const back = useGoBack(page.id);
  const did = useDid();
  const who = (v: PageVersion) => {
    if (v.by === "") return t("who.gone");
    if (v.by_agent) return v.by == null ? t("who.agent") : t("who.agentFor", { name: v.by });
    return v.by ?? t("who.you");
  };
  const failed = back.error ?? (versions.data ? null : versions.error);
  return (
    <Screen>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {back.isSuccess && <Notice tone="ok">{t("isBack")}</Notice>}
      {versions.isPending && <SkeletonRows />}
      {versions.data && (
        <Note>
          {versions.data.length === 0
            ? t("none")
            : `${t(isOwn(page) ? "intro" : "introShared")} ${t("kept")}`}
        </Note>
      )}
      {versions.data?.map((v) => {
        const path = behindPath({ ...page, picture: v.picture });
        const what = did(v);
        return (
          <View key={v.id} style={[styles.card, { backgroundColor: theme.surface, borderColor: theme.line }]}>
            <View style={styles.line}>
              <View style={styles.picture}>
                <Miniature
                  tiles={v.tiles}
                  colour={v.colour}
                  behind={path && v.picture ? { path, looks: v.picture } : undefined}
                />
              </View>
              <View style={styles.said}>
                <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
                  {who(v)}
                </Text>
                <Text style={[styles.what, { color: theme.text }]}>{what}</Text>
                <Note>{format.relativeTime(new Date(v.changed_at), Date.now())}</Note>
              </View>
            </View>
            <Button
              small
              kind="light"
              label={t("back")}
              accessibilityLabel={t("backTo", { what })}
              busy={back.isPending && back.variables === v.id}
              onPress={() => back.mutate(v.id)}
            />
          </View>
        );
      })}
    </Screen>
  );
}

/** What the person kept, until the app is closed: it is not said again. */
const kept = new Set<string>();
/** Whether the person chose to keep this change of the assistant: nothing is said of it again. */
export const isKept = (undo: string) => kept.has(undo);

/** The assistant changed the page: for a day, one press takes it back. */
export function AgentDid({ page, onAll }: { page: Page; onAll: () => void }) {
  const t = useTranslations("shared.pages.history");
  const theme = useTheme();
  const failure = useFailure();
  const format = useFormatter();
  const back = useGoBack(page.id);
  const [, setKept] = useState(0);
  const undo = page.undo;
  if (!undo || kept.has(undo)) return null;
  return (
    <View style={[styles.card, { backgroundColor: theme.surface, borderColor: theme.line }]}>
      <Text style={[styles.what, { color: theme.text }]}>
        {t("agentDid", { ago: format.relativeTime(new Date(page.updated_at), Date.now()) })}
      </Text>
      {back.isError && <Notice tone="danger">{failure(back.error)}</Notice>}
      <View style={styles.ways}>
        <Button small label={t("undo")} busy={back.isPending} onPress={() => back.mutate(undo)} />
        <Button
          small
          kind="neutral"
          label={t("keep")}
          onPress={() => {
            kept.add(undo);
            setKept((n) => n + 1);
          }}
        />
        <Button small kind="plain" label={t("all")} onPress={onAll} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  card: { borderWidth: 1, borderRadius: 16, padding: 12, gap: 10 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  picture: { width: 112 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 15, lineHeight: 21, fontWeight: "600" },
  what: { fontSize: 14, lineHeight: 20 },
  ways: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
});
