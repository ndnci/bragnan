"use client";

import { Button, Textarea } from "@mantine/core";
import { IconSend } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCan, type Capability } from "@/lib/access";
import { useAskForFeature, useOfferedFeatures } from "@/lib/api";
import { useFeatureWords } from "@/lib/features";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { Explained, InfoBadge } from "./Explain";
import { FormModal } from "./FormModal";
import { useNotify } from "./panels/ui";

/** The server keeps no more (`feature_requests::MAX_NOTE`). */
const MOST = 500;

/**
 * The way out of a dead end: beside a text saying that something is off here, who may turn it on goes to its screen,
 * and anybody else asks the administrators for it, without looking for where that is done.
 */
export function AskAdministrators({
  feature,
  section = "features",
  needs = "features",
}: {
  /** One of `contracts/features.json`. */
  feature: string;
  /** Where it is turned on, and what the role of an administrator covers for that. */
  section?: string;
  needs?: Capability;
}) {
  const t = useTranslations("offered");
  const may = useCan(needs);
  const words = useFeatureWords();
  const openSettings = useUi((s) => s.openSettings);
  const ago = useRelativeTime();
  const offered = useOfferedFeatures();
  const [asking, setAsking] = useState(false);
  const f = offered.data?.find((o) => o.id === feature);
  if (may)
    return (
      <Explained info={t("turnOnInfo")}>
        <Button size="xs" variant="default" onClick={() => openSettings(section)}>
          {t("turnOn")}
        </Button>
      </Explained>
    );
  if (!f || f.on) return null;
  if (f.asked_at)
    return (
      <InfoBadge info={t("askedInfo", { when: ago(f.asked_at) })} variant="light">
        {t("asked")}
      </InfoBadge>
    );
  if (!f.askable) return null;
  const { name } = words(feature);
  return (
    <>
      <Explained info={t("askInfo")}>
        <Button size="xs" variant="light" onClick={() => setAsking(true)}>
          {t("askAdministrators")}
        </Button>
      </Explained>
      <FormModal opened={asking} onClose={() => setAsking(false)} title={name}>
        <AskForFeature id={feature} on={false} name={name} onClose={() => setAsking(false)} />
      </FormModal>
    </>
  );
}

/** The reason goes with the request: the administrators decide with it. */
export function AskForFeature({
  id,
  on,
  name,
  onClose,
}: {
  id: string;
  on: boolean;
  name: string;
  onClose: () => void;
}) {
  const t = useTranslations("offered");
  const all = useTranslations("common");
  const notify = useNotify();
  const ask = useAskForFeature();
  const [note, setNote] = useState("");
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        ask.mutate(
          { id, note: note.trim() },
          {
            onSuccess: () => (notify.saved(t(on ? "sentOff" : "sent", { name })), onClose()),
            onError: notify.error,
          },
        );
      }}
    >
      <Textarea
        data-autofocus
        autoFocus
        label={t(on ? "whyOff" : "why")}
        description={t("whyHelp")}
        maxLength={MOST}
        autosize
        minRows={2}
        value={note}
        onChange={(e) => setNote(e.currentTarget.value)}
      />
      <div className="flex flex-wrap gap-2">
        <Explained info={t("sendInfo")}>
          <Button
            type="submit"
            size="xs"
            loading={ask.isPending}
            leftSection={<IconSend size={14} aria-hidden="true" />}
          >
            {t("send")}
          </Button>
        </Explained>
        <Button size="xs" variant="subtle" color="gray" onClick={onClose}>
          {all("cancel")}
        </Button>
      </div>
    </form>
  );
}
