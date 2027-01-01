/** What is set for everybody in a shared space: the models that may be chosen, and the instructions. */
import { useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { Schemas } from "@bragnan/sdk";
import { useSetSpaceModelChoice, useSpaceModelChoice } from "@/people";
import type { Space } from "@/spaces";
import { useModels } from "../composer/message";
import { useFailure } from "../failure";
import { Instructions, useGuidance } from "../Instructions";
import { Button, Card, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { Sheet } from "../Sheet";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { runs } from "./Members";

type Policy = Schemas["ModelChoicePolicyDto"];
const MODES = ["off", "all", "list"] as const;

export function SpaceSettings({ space }: { space: Space }) {
  const t = useTranslations("shared.people");
  return (
    <ScrollView contentContainerStyle={styles.body}>
      {!runs(space) && <Note>{t("onlyManagers")}</Note>}
      <ModelChoice space={space} />
      <Guidance space={space} />
    </ScrollView>
  );
}

function ModelChoice({ space }: { space: Space }) {
  const t = useTranslations("shared.people.models");
  const theme = useTheme();
  const failure = useFailure();
  const tc = useTranslations("common");
  const choice = useSpaceModelChoice(space.id);
  const [open, setOpen] = useState(false);
  if (choice.isError) return <Notice tone="danger">{failure(choice.error)}</Notice>;
  if (!choice.data) return <SkeletonRows />;
  const { choice: policy, can_manage } = choice.data;
  const now =
    policy.mode === "list"
      ? t("summary.list", { count: policy.models?.length ?? 0 })
      : t(`summary.${policy.mode === "all" ? "all" : "off"}`);
  return (
    <Card>
      <Text style={[styles.name, { color: theme.text }]}>{t("title")}</Text>
      <Text style={{ color: theme.text }}>{now}</Text>
      <Note>{t("info")}</Note>
      {can_manage && (
        <View style={styles.start}>
          <Button small kind="neutral" icon="pencil" label={t("edit")} onPress={() => setOpen(true)} />
        </View>
      )}
      <Sheet
        open={open}
        title={t("editWho", { name: space.name })}
        close={tc("cancel")}
        onClose={() => setOpen(false)}
      >
        <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.fields}>
          {open && <ChoiceFields space={space.id} saved={policy} onDone={() => setOpen(false)} />}
        </ScrollView>
      </Sheet>
    </Card>
  );
}

function ChoiceFields({ space, saved, onDone }: { space: string; saved: Policy; onDone: () => void }) {
  const t = useTranslations("shared.people.models");
  const failure = useFailure();
  const save = useSetSpaceModelChoice(space);
  const { choice } = useModels(null);
  const [mode, setMode] = useState(MODES.find((m) => m === saved.mode) ?? "off");
  const [models, setModels] = useState(saved.models ?? []);
  // The same model can come from several providers, and one that was chosen may be gone: it stays until it is taken off.
  const all = [...new Set([...models, ...(choice?.models ?? []).map((m) => m.model)])].sort();
  const lacks = mode === "list" && models.length === 0;
  return (
    <>
      <Pick
        titled
        label={t("mode")}
        options={MODES.map((m) => ({ value: m, label: t(`modes.${m}`) }))}
        chosen={[mode]}
        onChange={([m]) => setMode(MODES.find((x) => x === m) ?? "off")}
      />
      {mode === "list" && (
        <Pick
          many
          titled
          label={t("models")}
          options={all.map((m) => ({ value: m, label: m }))}
          chosen={models}
          onChange={setModels}
        />
      )}
      {lacks && <Note>{t("modelsRequired")}</Note>}
      {save.isError && <Notice tone="danger">{failure(save.error)}</Notice>}
      <Button
        label={t("save")}
        busy={save.isPending}
        disabled={lacks}
        onPress={() => save.mutate({ mode, models: mode === "list" ? models : [] }, { onSuccess: onDone })}
      />
    </>
  );
}

function Guidance({ space }: { space: Space }) {
  const t = useTranslations("shared.guidance");
  const theme = useTheme();
  const failure = useFailure();
  const place = { kind: "space", id: space.id } as const;
  const guidance = useGuidance(place);
  const [open, setOpen] = useState(false);
  if (guidance.isError) return <Notice tone="danger">{failure(guidance.error)}</Notice>;
  if (!guidance.data) return <SkeletonRows />;
  const { words, files, tools_off, can_change } = guidance.data;
  const facts = [
    files.length > 0 && t("facts.files", { count: files.length }),
    tools_off.length > 0 && t("facts.tools", { count: tools_off.length }),
  ].filter(Boolean);
  const some = words !== "" || facts.length > 0;
  return (
    <Card>
      <Text style={[styles.name, { color: theme.text }]}>{t("title")}</Text>
      {words !== "" && (
        <Text numberOfLines={6} style={{ color: theme.text }}>
          {words}
        </Text>
      )}
      {facts.length > 0 && <Note>{facts.join(" · ")}</Note>}
      {!some && <Note>{t("noneSpace")}</Note>}
      {can_change && (
        <View style={styles.start}>
          <Button
            small
            kind="neutral"
            icon="pencil"
            label={t(some ? "edit" : "write")}
            accessibilityHint={t("spaceInfo")}
            onPress={() => setOpen(true)}
          />
        </View>
      )}
      <Instructions place={place} title={space.name} open={open} onClose={() => setOpen(false)} />
    </Card>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 10 },
  fields: { gap: 12, paddingBottom: 12 },
  name: { fontSize: 16, fontWeight: "600" },
  start: { alignItems: "flex-start" },
});
