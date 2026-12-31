"use client";

import { Button } from "@mantine/core";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { knows } from "@bragnan/client/voice";
import { confirmAction } from "@/components/Confirm";
import { Explained, InfoBadge } from "@/components/Explain";
import { Notice } from "@/components/Notice";
import { useBenchmarkVoiceModel, useRemoveVoiceModel } from "@/lib/api";
import { nameOf } from "@/lib/reference";
import { useNotify } from "../ui";
import type { LocalModel } from "./InstallVoice";
import { useSizes } from "./words";

const RATING = { suited: "teal", limited: "yellow", not_recommended: "red" } as const;

/** One model of the voice service: what it is good for, how it does on this server, and what can be done with it. */
export function VoiceModelRow({
  model,
  advised,
  canManage,
  installing,
  failed,
  onInstall,
}: {
  model: LocalModel;
  advised: boolean;
  canManage: boolean;
  installing: boolean;
  failed?: string;
  /** Opens the window of its installation, also while it goes on. */
  onInstall: () => void;
}) {
  const t = useTranslations("voice.local");
  const tv = useTranslations("voice");
  const locale = useLocale();
  const format = useFormatter();
  const notify = useNotify();
  const remove = useRemoveVoiceModel();
  const bench = useBenchmarkVoiceModel();
  const { mb } = useSizes();
  const rating = model.assessment.rating as keyof typeof RATING;
  const percent = model.receiving
    ? Math.round((model.receiving.received / model.receiving.total) * 100)
    : null;
  const under = percent !== null || installing;
  const language = (code: string) => nameOf("language", code, locale);
  const good = `good.${model.id}`;
  const facts = [
    model.kind === "tts" && model.languages.map(language).join(", "),
    model.gender && tv(`gender.${model.gender}`),
    t("size", { size: mb(model.size) }),
    model.license,
  ].filter(Boolean);

  return (
    <li
      className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2.5"
      data-testid={`voice-model-${model.id}`}
    >
      <div className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1">
        <div className="min-w-0 flex-[1_1_240px]">
          <p className="m-0 text-sm font-medium">{model.name}</p>
          {t.has(good) && <p className="m-0 text-xs">{t(good)}</p>}
          <p className="m-0 text-xs text-muted">{facts.join(" · ")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {advised && !model.installed && (
            <InfoBadge info={t("advisedInfo")} variant="light">
              {t("advised")}
            </InfoBadge>
          )}
          {model.installed ? (
            <InfoBadge info={t("installedInfo")} color="teal" variant="light">
              {t("installed")}
            </InfoBadge>
          ) : under ? (
            <InfoBadge info={t("receivingInfo")} color="blue" variant="light">
              {percent !== null ? t("receiving", { percent }) : t("waiting")}
            </InfoBadge>
          ) : null}
          {rating !== "suited" && (
            <InfoBadge info={t(`ratingInfo.${rating}`)} color={RATING[rating] ?? "gray"} variant="light">
              {t(`rating.${rating}`)}
            </InfoBadge>
          )}
        </div>
      </div>
      {model.kind !== "tts" && model.ram_mb != null && (
        <p className="m-0 text-xs text-muted">{t("ram", { memory: mb(model.ram_mb * 2 ** 20) })}</p>
      )}
      {!knows(model, locale) && model.kind === "stt" && (
        <p className="m-0 text-xs text-warn">{t("notYours", { language: language(locale) })}</p>
      )}
      {model.assessment.reasons.length > 0 && (
        <p className="m-0 text-xs text-muted">
          {model.assessment.reasons.map((r) => t(`reasons.${r}`)).join(" ")}
        </p>
      )}
      {failed && !model.installed && !under && <Notice role="alert">{t("failed", { error: failed })}</Notice>}
      {bench.data && (
        <p className="m-0 text-xs text-muted" role="status">
          {t(bench.data.factor < 1 ? "benchFast" : "benchSlow", {
            factor: format.number(bench.data.factor, { maximumFractionDigits: 2 }),
          })}
        </p>
      )}
      {canManage && (
        <div className="flex flex-wrap gap-2">
          {!model.installed ? (
            <Button size="compact-sm" variant={advised ? "filled" : "light"} onClick={onInstall}>
              {under ? t("follow") : t("install")}
            </Button>
          ) : (
            <>
              {model.kind !== "who" && (
                <Explained info={t("measureInfo")}>
                  <Button
                    size="compact-sm"
                    variant="default"
                    loading={bench.isPending}
                    onClick={() => bench.mutate(model.id, { onError: notify.error })}
                  >
                    {t("measure")}
                  </Button>
                </Explained>
              )}
              <Button
                size="compact-sm"
                variant="subtle"
                color="red"
                loading={remove.isPending}
                onClick={async () => {
                  const asked = {
                    message: t("removeConfirm", { name: model.name }),
                    confirmLabel: t("remove"),
                  };
                  if (!(await confirmAction(asked))) return;
                  remove.mutate(model.id, { onError: notify.error });
                }}
              >
                {t("remove")}
              </Button>
            </>
          )}
        </div>
      )}
    </li>
  );
}
