/** Settings: the person's phrase, and whether this phone listens for it. */
import { useState } from "react";
import { Alert, Linking, View } from "react-native";
import { requestRecordingPermissionsAsync } from "expo-audio";
import { useTranslations } from "use-intl";
import { SENSITIVITIES, USUAL_PHRASE, type Sensitivity } from "@bragnan/wake";
import { choose, useChoices } from "@/phone";
import { useApp } from "@/state";
import { listenAgain, setWake, useForgetWakePhrase, useSaveWakePhrase, useWake, useWakePhrase } from "@/wake";
import { Button, Label, Note, Notice, Row, Title, Toggle } from "../kit";
import { Pick } from "../Pick";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";
import { WakeSetup } from "./WakeSetup";

export function WakeSettings() {
  const t = useTranslations("shared.wake");
  const tw = useTranslations("wake");
  const tc = useTranslations("common");
  const theme = useTheme();
  const { instance } = useApp();
  const choices = useChoices();
  const { data } = useWakePhrase();
  const save = useSaveWakePhrase();
  const forget = useForgetWakePhrase();
  const { trouble } = useWake();
  const [open, setOpen] = useState(false);
  if (!data || !instance || !choices) return null;
  const kept = data.phrase ?? null;
  const others = choices.wakes.filter((id) => id !== instance.id);

  const listen = async (on: boolean) => {
    if (on && !(await requestRecordingPermissionsAsync()).granted) return setWake({ trouble: "denied" });
    listenAgain();
    await choose({ wakes: on ? [...others, instance.id] : others });
  };
  const remove = () =>
    Alert.alert(t("forget"), t("forgetConfirm"), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("forget"), style: "destructive", onPress: () => forget.mutate() },
    ]);

  return (
    <>
      <Title>{t("title")}</Title>
      <Note>{t("intro", { phrase: kept?.phrase ?? USUAL_PHRASE })}</Note>
      {!data.allowed ? (
        <Note>{t("notAllowed")}</Note>
      ) : !kept ? (
        <Button label={t("choose")} onPress={() => setOpen(true)} />
      ) : (
        <>
          <Label>{t("quoted", { phrase: kept.phrase })}</Label>
          <Row>
            <View style={{ flex: 1, gap: 2 }}>
              <Text style={{ color: theme.text, fontSize: 16 }}>{tw("here")}</Text>
              <Note>{tw("hereHint")}</Note>
            </View>
            <Toggle
              label={tw("here")}
              value={choices.wakes.includes(instance.id)}
              onChange={(on) => void listen(on)}
            />
          </Row>
          {trouble && (
            <>
              <Notice tone="danger">{tw(trouble)}</Notice>
              {trouble === "denied" && (
                <Button kind="plain" label={tw("openSettings")} onPress={() => void Linking.openSettings()} />
              )}
              <Button kind="plain" label={t("tryAgain")} onPress={() => void listen(true)} />
            </>
          )}
          <Label>{t("sensitivity.label")}</Label>
          <Pick
            label={t("sensitivity.label")}
            options={SENSITIVITIES.map((value) => ({ value, label: t(`sensitivity.${value}`) }))}
            chosen={[kept.sensitivity]}
            onChange={([v]) => v && save.mutate({ ...kept, sensitivity: v as Sensitivity })}
          />
          <Note>{t(`sensitivity.${kept.sensitivity}Hint`)}</Note>
          <Button kind="plain" label={t("another")} onPress={() => setOpen(true)} />
          <Button kind="danger" label={t("forget")} busy={forget.isPending} onPress={remove} />
          {(save.isError || forget.isError) && <Notice tone="danger">{tc("error")}</Notice>}
        </>
      )}
      <Note>{t("privacy")}</Note>
      {open && <WakeSetup current={kept} onKept={() => void listen(true)} onClose={() => setOpen(false)} />}
    </>
  );
}
