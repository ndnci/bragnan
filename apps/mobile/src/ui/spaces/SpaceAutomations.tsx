/** The automations that answer everybody in a shared space (ADR-0271). They are made and changed on the web, as all of them. */
import { Alert, ScrollView, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import {
  usePauseSpaceAutomation,
  useSpaceAutomationInBrief,
  useSpaceAutomations,
  useTellOfAutomation,
  type Space,
  type SpaceAutomation,
} from "@/spaces";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Badge, Button, Card, Note, Notice, Toggle } from "../kit";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";

export function SpaceAutomations({ space, onOpen }: { space: Space; onOpen: (thread: string) => void }) {
  const t = useTranslations("shared.spaces.automations");
  const theme = useTheme();
  const failure = useFailure();
  const found = useSpaceAutomations(space.id);
  return (
    <ScrollView contentContainerStyle={styles.body}>
      {found.isError && <Notice tone="danger">{failure(found.error)}</Notice>}
      {found.isPending && <SkeletonRows />}
      {found.data?.length === 0 && (
        <View style={styles.none}>
          <Icon name="bolt" color={theme.accent} size={36} />
          <Text style={[styles.name, { color: theme.text }]}>{t("none")}</Text>
        </View>
      )}
      {found.data && <Note>{t("about")}</Note>}
      {found.data?.map((a) => (
        <One key={a.id} automation={a} space={space} onOpen={onOpen} />
      ))}
    </ScrollView>
  );
}

function One({
  automation: a,
  space,
  onOpen,
}: {
  automation: SpaceAutomation;
  space: Space;
  onOpen: (thread: string) => void;
}) {
  const t = useTranslations("shared.spaces");
  const format = useFormatter();
  const theme = useTheme();
  const failure = useFailure();
  const pause = usePauseSpaceAutomation(space.id);
  const tell = useTellOfAutomation(space.id);
  const inBrief = useSpaceAutomationInBrief(space.id);
  const active = a.status === "active";
  const runs = space.role === "owner" || space.role === "admin";
  const { thread_id: thread } = a;
  const next =
    active && a.next_run_at
      ? t("nextRun", {
          when: format.dateTime(new Date(a.next_run_at), {
            dateStyle: "medium",
            timeStyle: "short",
            timeZone: a.timezone,
          }),
        })
      : a.trigger === "event" && t("automations.onEvent");
  const ask = () =>
    Alert.alert(t("surePause.title", { name: a.name }), t("surePause.what", { who: a.who }), [
      { text: t("cancel"), style: "cancel" },
      {
        text: t("surePause.do"),
        style: "destructive",
        onPress: () => pause.mutate(a.id, { onError: (e: Error) => Alert.alert(failure(e)) }),
      },
    ]);
  return (
    <Card>
      <View style={styles.head}>
        <Text style={[styles.name, { color: theme.text }]}>{a.name}</Text>
        {!active && <Badge tone="muted">{t("paused")}</Badge>}
      </View>
      <Note>
        {[a.mine ? t("automations.yours") : t("automations.of", { name: a.who }), next]
          .filter(Boolean)
          .join(" · ")}
      </Note>
      {!active && <Note>{t("automations.pausedInfo", { name: a.who })}</Note>}
      <View style={styles.told}>
        <View style={styles.words}>
          <Text style={{ color: theme.text }}>{t("automations.told")}</Text>
          <Note>{t("toldInfo")}</Note>
        </View>
        <Toggle
          label={t("automations.told")}
          value={a.told}
          disabled={tell.isPending}
          onChange={(told) =>
            tell.mutate({ id: a.id, told }, { onError: (e: Error) => Alert.alert(failure(e)) })
          }
        />
      </View>
      {a.in_brief && (
        <View style={styles.told}>
          <View style={styles.words}>
            <Text style={{ color: theme.text }}>{t("automations.inBrief")}</Text>
            <Note>{a.in_brief === "after" ? t("automations.afterBrief") : t("briefInfo")}</Note>
          </View>
          <Toggle
            label={t("automations.inBrief")}
            value={a.in_brief === "told"}
            disabled={inBrief.isPending || a.in_brief === "after"}
            onChange={(told) =>
              inBrief.mutate({ id: a.id, told }, { onError: (e: Error) => Alert.alert(failure(e)) })
            }
          />
        </View>
      )}
      <Actions>
        {runs && active && !a.mine && (
          <Button kind="neutral" label={t("automations.pause")} busy={pause.isPending} onPress={ask} />
        )}
        {thread && <Button label={t("automations.answers")} onPress={() => onOpen(thread)} />}
      </Actions>
    </Card>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 10 },
  none: { alignItems: "center", gap: 8, paddingVertical: 40, paddingHorizontal: 16 },
  head: { flexDirection: "row", alignItems: "flex-start", gap: 8 },
  told: { flexDirection: "row", alignItems: "center", gap: 12 },
  words: { flex: 1, gap: 2 },
  name: { flex: 1, fontSize: 16, fontWeight: "600" },
});
