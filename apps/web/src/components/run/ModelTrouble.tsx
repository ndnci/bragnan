"use client";

import { Button, Collapse } from "@mantine/core";
import { Alert } from "@/components/Alert";
import type { NextModel } from "@bragnan/client/modelChoice";
import { originalError, shortModel, type PicturesUnseen } from "@bragnan/client/modelTrouble";
import { IconChevronDown, IconCpu, IconPhotoOff } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { useModelChoice } from "@/lib/api";
import { useUi } from "@/lib/store";
import { choicePlace } from "../composer/ModelPicker";
import { CopyIcon } from "../Copy";
import { FormModal } from "../FormModal";
import { useCurrentWorkspace } from "../WorkspaceIcon";
import { Explained } from "../Explain";

function Words({ words, tall }: { words: string; tall?: boolean }) {
  return (
    <div className="relative rounded-lg border border-line bg-bg">
      <pre
        tabIndex={0}
        dir="ltr"
        className={`m-0 ${tall ? "max-h-[60vh]" : "max-h-48"} overflow-auto p-3 pe-10 text-start font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-ink select-text [overflow-wrap:anywhere]`}
        data-testid="original-error"
      >
        {words}
      </pre>
      <span className="absolute end-1.5 top-1.5">
        <CopyIcon value={words} />
      </span>
    </div>
  );
}

/**
 * The words of the server or of the provider of the model, folded: what they mean is said above in plain words.
 * `apart`: in a window, from a place too small for them (the bubble beside the sphere).
 */
export function OriginalError({ text, apart = false }: { text: string; apart?: boolean }) {
  const t = useTranslations("modelTrouble");
  const [open, setOpen] = useState(false);
  const id = useId();
  const words = originalError(text);
  return (
    <div className="flex w-full min-w-0 flex-col items-start gap-1.5">
      <Button
        size="compact-xs"
        variant="subtle"
        color="gray"
        className="-ms-2"
        aria-haspopup={apart ? "dialog" : undefined}
        aria-expanded={apart ? undefined : open}
        aria-controls={apart ? undefined : id}
        rightSection={
          !apart && (
            <IconChevronDown
              size={13}
              className={`transition-transform ${open ? "rotate-180" : ""}`}
              aria-hidden="true"
            />
          )
        }
        onClick={() => setOpen(!open)}
      >
        {t(open && !apart ? "hideOriginal" : "original")}
      </Button>
      {apart ? (
        <FormModal opened={open} onClose={() => setOpen(false)} title={t("title")}>
          <Words words={words} tall />
        </FormModal>
      ) : (
        <Collapse expanded={open} id={id} className="w-full">
          <Words words={words} />
        </Collapse>
      )}
    </div>
  );
}

/**
 * Under an answer written without the pictures that came with the request (ADR-0145): why, and the same
 * request again with a model that reads them.
 */
export function PicturesNote({
  unseen,
  onRetry,
  asking,
}: {
  unseen: PicturesUnseen;
  /** Once the answer is there: asks the same again. */
  onRetry?: () => void;
  asking: boolean;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("modelTrouble.pictures");
  const tr = useTranslations("run");
  const setNextModel = useUi((s) => s.setNextModel);
  const setModelPicker = useUi((s) => s.setModelPicker);
  const openSettings = useUi((s) => s.openSettings);
  const choice = useModelChoice(choicePlace(useCurrentWorkspace()), true);
  const mayChoose = choice.data?.allowed === true;
  const again = (model: NextModel) => {
    setNextModel(model);
    onRetry?.();
  };
  const [first, ...others] = mayChoose ? unseen.offers : [];
  return (
    <Alert
      color="yellow"
      variant="light"
      radius="lg"
      icon={<IconPhotoOff size={18} aria-hidden="true" />}
      title={unseen.blind ? t("blind", { model: shortModel(unseen.model) }) : t("refused")}
      data-testid="pictures-unseen"
    >
      <div className="flex flex-col items-start gap-2.5">
        <p className="m-0 text-xs">
          {t("about")} {t(first ? "again" : mayChoose ? "choose" : "settings")}
        </p>
        {choice.data && !mayChoose && (
          <Button size="compact-sm" radius="xl" variant="light" onClick={() => openSettings("models")}>
            {tr("openModels")}
          </Button>
        )}
        {onRetry && mayChoose && (
          <div className="flex flex-wrap gap-2">
            {[first, ...others].map(
              (offer, i) =>
                offer && (
                  <Explained key={`${offer.provider_id} ${offer.model}`} info={tips("askModel")}>
                    <Button
                      size="compact-sm"
                      radius="xl"
                      variant={i === 0 ? "filled" : "light"}
                      title={offer.model}
                      className="h-auto max-w-full py-1"
                      styles={{ label: { whiteSpace: "normal", overflowWrap: "anywhere", lineHeight: 1.25 } }}
                      leftSection={<IconCpu size={14} aria-hidden="true" />}
                      loading={asking}
                      onClick={() => again(offer)}
                    >
                      {t("with", { model: shortModel(offer.model) })}
                    </Button>
                  </Explained>
                ),
            )}
            <Button size="compact-sm" radius="xl" variant="light" onClick={() => setModelPicker(true)}>
              {tr("chooseModel")}
            </Button>
          </div>
        )}
        {unseen.error && <OriginalError text={unseen.error} />}
      </div>
    </Alert>
  );
}
