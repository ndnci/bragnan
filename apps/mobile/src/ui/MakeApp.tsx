/**
 * "Make an app of this" (ADR-0139): the answer becomes the page of an app, as it is. The phone app has no
 * screen for apps: the draft opens on the site, where the person reads what it may do and installs it.
 */
import { useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { useMutation } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "./failure";
import { Actions, Button, Field, Note, Notice } from "./kit";
import { Sheet } from "./Sheet";

const LONGEST_NAME = 60;

export function MakeApp({ runId }: { runId: string }) {
  const t = useTranslations("shared.makeApp");
  const ta = useTranslations("answer");
  const tv = useTranslations("views");
  const failure = useFailure();
  const api = useApi();
  const { session } = useApp();
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const make = useMutation({
    mutationFn: () =>
      unwrap(api.POST("/api/v1/runs/{id}/app", { params: { path: { id: runId } }, body: { title } })),
  });
  const site = session?.instance.url.replace(/\/$/, "");
  const draft = make.data;
  const gone = make.error instanceof ApiError && make.error.fields.some((f) => f.code === "api_gone");
  const why = make.error && (gone ? t("gone") : failure(make.error));
  return (
    <View style={styles.way}>
      <Button kind="plain" small label={t("title")} onPress={() => setOpen(true)} />
      <Sheet scrolls open={open} title={t("title")} close={tv("close")} onClose={() => setOpen(false)}>
        {draft ? (
          <>
            <Note tone="ok">{ta("appMade", { name: draft.name ?? title })}</Note>
            {site && (
              <Button
                label={ta("openDraft")}
                onPress={() => void Linking.openURL(`${site}/apps/drafts/${draft.id}`).catch(() => undefined)}
              />
            )}
          </>
        ) : (
          <>
            <Note>{t("intro")}</Note>
            {(["keeps", "keys", "private"] as const).map((what) => (
              <Note key={what}>{`•  ${t(what)}`}</Note>
            ))}
            <Field label={t("name")} value={title} onChangeText={setTitle} maxLength={LONGEST_NAME} />
            <Note>{t("nameHint")}</Note>
            {why && <Notice tone="danger">{why}</Notice>}
            <Actions end>
              <Button label={t("make")} busy={make.isPending} onPress={() => make.mutate()} />
            </Actions>
          </>
        )}
      </Sheet>
    </View>
  );
}

const styles = StyleSheet.create({ way: { alignItems: "flex-start" } });
