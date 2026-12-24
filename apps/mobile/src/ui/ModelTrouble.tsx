/** Why a model could not do what was asked, in plain words, with the words of its provider folded below (ADR-0145):
 *  the web's `ModelTrouble`. */
import { useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { RunView } from "@bragnan/client";
import type { NextModel } from "@bragnan/client/modelChoice";
import { originalError, shortModel, type PicturesUnseen } from "@bragnan/client/modelTrouble";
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
          kind="plain"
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

/** Why the request failed. */
export function RunFailed({ view }: { view: RunView }) {
  const t = useTranslations("shared.modelTrouble.failed");
  const tc = useTranslations("chat");
  if (!view.failure) return <Notice tone="danger">{tc("failed", { error: view.error ?? "" })}</Notice>;
  return (
    <View style={styles.trouble}>
      <Notice tone="danger">{t(view.failure)}</Notice>
      {view.error && <OriginalError text={view.error} />}
    </View>
  );
}

/** Under an answer written without the pictures of the request: why, and the models that read them. */
export function PicturesNote({
  unseen,
  onAgain,
  busy,
}: {
  unseen: PicturesUnseen;
  /** Once the answer is there: asks the same again with this model. */
  onAgain?: (model: NextModel) => void;
  busy: boolean;
}) {
  const t = useTranslations("shared.modelTrouble.pictures");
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
      {onAgain && offers.length > 0 && (
        <View style={styles.row}>
          {offers.map((offer, i) => (
            <Button
              key={`${offer.provider_id} ${offer.model}`}
              small
              kind={i === 0 ? "primary" : "plain"}
              label={t("with", { model: shortModel(offer.model) })}
              busy={busy}
              onPress={() => onAgain(offer)}
            />
          ))}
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
