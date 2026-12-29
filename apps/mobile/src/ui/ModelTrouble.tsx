/** Why a model could not do what was asked, in plain words, with the words of its provider folded below (ADR-0145):
 *  the web's `ModelTrouble`. */
import { useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { RunView } from "@bragnan/client";
import type { NextModel } from "@bragnan/client/modelChoice";
import { originalError, providerSaid, shortModel, type PicturesUnseen } from "@bragnan/client/modelTrouble";
import { useModels } from "./composer/message";
import { MONO } from "./fonts";
import { Button, Notice } from "./kit";
import { Text } from "./Text";
import { useTheme } from "./theme";

function OriginalError({ text }: { text: string }) {
  const t = useTranslations("shared.modelTrouble");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  return (
    <View style={styles.original}>
      <View style={styles.row}>
        <Button
          small
          kind="quiet"
          expanded={open}
          label={t(open ? "hideOriginal" : "original")}
          onPress={() => setOpen(!open)}
        />
      </View>
      {open && (
        <ScrollView
          nestedScrollEnabled
          style={[styles.code, { borderColor: theme.line, backgroundColor: theme.surface }]}
        >
          <Text selectable style={[styles.mono, { color: theme.text }]}>
            {originalError(text)}
          </Text>
        </ScrollView>
      )}
    </View>
  );
}

/** Why the request failed, and what can be done. */
export function RunFailed({
  view,
  onAgain,
  onChoose,
  busy,
}: {
  view: RunView;
  /** Asks the same again: for the last request on screen. */
  onAgain?: () => void;
  /** Opens the list of models. */
  onChoose: () => void;
  busy: boolean;
}) {
  const t = useTranslations("shared.modelTrouble");
  const tc = useTranslations("common");
  const said = useTranslations("chat");
  const mayChoose = useModels(null).choice?.allowed === true;
  return (
    <View style={styles.trouble}>
      <Notice tone="danger">
        {view.failure ? t(`failed.${view.failure}`) : said("failed", { error: view.error ?? "" })}
      </Notice>
      {onAgain && (
        <View style={styles.row}>
          <Button small icon="refresh" kind="light" label={tc("retry")} busy={busy} onPress={onAgain} />
          {view.failure && mayChoose && (
            <Button small icon="model" kind="light" label={t("choose")} onPress={onChoose} />
          )}
        </View>
      )}
      {providerSaid(view.failure) && view.error && <OriginalError text={view.error} />}
    </View>
  );
}

/** Under an answer written without the pictures of the request: why, and the models that read them. */
export function PicturesNote({
  unseen,
  onAgain,
  onChoose,
  busy,
}: {
  unseen: PicturesUnseen;
  /** Once the answer is there: asks the same again with this model. */
  onAgain?: (model: NextModel) => void;
  /** Opens the list of models. */
  onChoose: () => void;
  busy: boolean;
}) {
  const t = useTranslations("shared.modelTrouble.pictures");
  const tt = useTranslations("shared.modelTrouble");
  const mayChoose = useModels(null).choice?.allowed === true;
  const offers = mayChoose ? unseen.offers : [];
  const title = unseen.blind ? t("blind", { model: shortModel(unseen.model) }) : t("refused");
  const next = t(offers.length > 0 ? "again" : mayChoose ? "choose" : "settings");
  return (
    <View style={styles.trouble}>
      <Notice>
        <Text style={styles.title}>{title}</Text>
        {`\n${t("about")} ${next}`}
      </Notice>
      {onAgain && mayChoose && (
        <View style={styles.row}>
          {offers.map((offer, i) => (
            <Button
              key={`${offer.provider_id} ${offer.model}`}
              small
              icon="model"
              kind={i === 0 ? "primary" : "light"}
              label={t("with", { model: shortModel(offer.model) })}
              busy={busy}
              onPress={() => onAgain(offer)}
            />
          ))}
          <Button small kind="light" label={tt("choose")} onPress={onChoose} />
        </View>
      )}
      {unseen.error && <OriginalError text={unseen.error} />}
    </View>
  );
}

const styles = StyleSheet.create({
  trouble: { gap: 8 },
  title: { fontWeight: "600" },
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  original: { gap: 6 },
  code: { maxHeight: 220, borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, padding: 10 },
  mono: { fontFamily: MONO, fontSize: 12, lineHeight: 17 },
});
