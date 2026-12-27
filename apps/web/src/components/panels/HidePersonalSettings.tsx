"use client";

import { Switch, TagsInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { HIDDEN_WORDS, useHiddenWords, useHidePersonal } from "@/lib/preferences";
import { Card } from "./ui";

/** Personal data taken out of what is sent to models (ADR-0197): for every service, and which words besides. */
export function HidePersonalSettings() {
  const t = useTranslations("hidePersonal");
  const [on, setOn] = useHidePersonal();
  const [words, setWords] = useHiddenWords();
  return (
    <Card id="hide-personal" title={t("title")} intro={t("about")}>
      <div className="flex flex-col gap-4">
        <Switch
          label={t("label")}
          description={t("hint")}
          checked={on}
          onChange={(e) => setOn(e.currentTarget.checked)}
        />
        <TagsInput
          className="max-w-xl"
          label={t("words")}
          description={t("wordsHint")}
          placeholder={words.length === 0 ? t("wordsPlaceholder") : undefined}
          value={words}
          maxTags={HIDDEN_WORDS.most}
          maxLength={HIDDEN_WORDS.longest}
          acceptValueOnBlur
          onChange={(all) =>
            setWords(all.map((w) => w.trim()).filter((w) => [...w].length >= HIDDEN_WORDS.shortest))
          }
        />
        {!on && words.length > 0 && <p className="m-0 text-xs text-muted">{t("wordsUnused")}</p>}
        <Alert color="gray">{t("limits")}</Alert>
      </div>
    </Card>
  );
}
