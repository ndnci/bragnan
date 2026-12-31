"use client";

import { Button, Loader, Progress } from "@mantine/core";
import { useLocale, useTranslations } from "next-intl";
import { knows } from "@bragnan/client/voice";
import { Alert } from "@/components/Alert";
import { Explained } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { Notice } from "@/components/Notice";
import {
  useInstallVoiceModel,
  useInstanceSettings,
  useLocalVoice,
  useSaveInstanceSetting,
  type LocalVoice,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { nameOf } from "@/lib/reference";
import { useNotify } from "../ui";
import { hostOf, useSizes } from "./words";

export type LocalModel = NonNullable<LocalVoice["status"]>["models"][number];

/**
 * Installs one model of the voice service: what it takes first, then where its download is, until it is ready. The
 * server goes on by itself: the window can be closed, and opened again.
 */
export function InstallVoice({ model, onClose }: { model: LocalModel | null; onClose: () => void }) {
  const t = useTranslations("voice.local");
  return (
    <FormModal
      opened={model !== null}
      onClose={onClose}
      title={model ? t("window.title", { name: model.name }) : ""}
    >
      {model && <Flow id={model.id} first={model} onClose={onClose} />}
    </FormModal>
  );
}

function Flow({ id, first, onClose }: { id: string; first: LocalModel; onClose: () => void }) {
  const t = useTranslations("voice.local");
  const tc = useTranslations();
  const locale = useLocale();
  const { mb } = useSizes();
  const { data } = useLocalVoice();
  const install = useInstallVoiceModel();
  const model = data?.status?.models.find((m) => m.id === id) ?? first;
  const failed = data?.failed.find((f) => f.model === id)?.error;
  const under = Boolean(model.receiving) || (data?.installing.includes(id) ?? false);
  const start = () => install.mutate(id);

  if (model.installed) return <Ready model={model} onClose={onClose} />;
  if (under || install.isPending) {
    const { received = 0, total = model.size } = model.receiving ?? {};
    return (
      <div className="flex flex-col gap-4" aria-live="polite">
        <p className="m-0 flex items-center gap-2 text-sm font-medium" role="status">
          <Loader size={16} />
          {model.receiving
            ? received < total
              ? t("window.receiving")
              : t("window.checking")
            : t("window.waiting")}
        </p>
        <Progress
          value={Math.round((received / total) * 100)}
          aria-label={t("window.receiving")}
          animated
          size="lg"
        />
        <p className="m-0 text-xs text-muted" data-testid="voice-received">
          {t("window.received", { done: mb(received), total: mb(total) })}
        </p>
        <div className="flex justify-end">
          <Explained info={t("window.backgroundInfo")}>
            <Button variant="default" onClick={onClose}>
              {t("window.background")}
            </Button>
          </Explained>
        </div>
      </div>
    );
  }
  const good = `good.${id}`;
  return (
    <div className="flex flex-col gap-4 text-sm">
      {t.has(good) && <p className="m-0">{t(good)}</p>}
      <p className="m-0">
        {t("window.before", { size: mb(model.size), host: hostOf(model.source), license: model.license })}
      </p>
      {model.ram_mb != null && <p className="m-0">{t("ram", { memory: mb(model.ram_mb * 2 ** 20) })}</p>}
      {!knows(model, locale) && (
        <Notice tone="warn">{t("notYours", { language: nameOf("language", locale, locale) })}</Notice>
      )}
      {model.assessment.rating === "not_recommended" && (
        <Notice tone="warn">{t("notRecommendedWarning")}</Notice>
      )}
      {(failed || install.isError) && (
        <Alert color="red">{failed ? t("failed", { error: failed }) : errorMessage(install.error, tc)}</Alert>
      )}
      <FormActions onCancel={onClose}>
        <Button onClick={start}>{failed ? tc("common.retry") : t("install")}</Button>
      </FormActions>
    </div>
  );
}

/** It is there: what uses it, and, for one that writes speech down, whether it does for everyone. */
function Ready({ model, onClose }: { model: LocalModel; onClose: () => void }) {
  const t = useTranslations("voice.local");
  const tc = useTranslations("common");
  const notify = useNotify();
  const settings = useInstanceSettings();
  const save = useSaveInstanceSetting();
  const setting = settings.data?.groups.flatMap((g) => g.settings).find((s) => s.id === "dictation");
  const by = setting?.fields.find((f) => f.name === "by")?.value ?? "device";
  const offers = model.kind === "stt" && setting && setting.source !== "environment" && by !== "server";
  return (
    <div className="flex flex-col gap-4">
      <Notice tone="ok" role="status">
        {t("window.ready", { name: model.name })}
      </Notice>
      <p className="m-0 text-sm">
        {t(offers ? "window.notYet" : `window.uses.${model.kind as "stt" | "tts" | "who"}`)}
      </p>
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant={offers ? "default" : "filled"} onClick={onClose}>
          {tc("close")}
        </Button>
        {offers && (
          <Explained info={t("window.useForAllInfo")}>
            <Button
              loading={save.isPending}
              onClick={() =>
                save.mutate(
                  { unit: "dictation", values: { by: "server" }, password: null },
                  {
                    onSuccess: () => {
                      notify.saved();
                      onClose();
                    },
                    onError: notify.error,
                  },
                )
              }
            >
              {t("window.useForAll")}
            </Button>
          </Explained>
        )}
      </div>
    </div>
  );
}
