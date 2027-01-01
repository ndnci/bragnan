"use client";

import { Button, Textarea } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useSetAutomationRules } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useNotify } from "../ui";

/** As the server has it (`bragnan_automations::MAX_RULES`). */
const MOST = 4000;

/**
 * How the person wants the work done each time the program of an automation wakes Bragnan (ADR-0296): in their words, and
 * read every time. What they say of it in a conversation is written here too, once they approve it.
 */
export function Rules({ id, rules }: { id: string; rules: string }) {
  const t = useTranslations("automations.rules");
  const tc = useTranslations("common");
  const notify = useNotify();
  const save = useSetAutomationRules();
  const [words, setWords] = useState(rules);
  return (
    <form
      className="flex flex-col gap-2"
      data-testid="automation-rules"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(
          { id, rules: words.trim() || null },
          { onSuccess: () => notify.saved(), onError: notify.error },
        );
      }}
    >
      <Textarea
        size="xs"
        label={t("label")}
        description={t("help")}
        placeholder={t("placeholder")}
        autosize
        minRows={2}
        maxRows={10}
        maxLength={MOST}
        value={words}
        error={save.error ? fieldErrors(save.error, tc).rules : undefined}
        onChange={(e) => setWords(e.currentTarget.value)}
      />
      {words.trim() !== rules && (
        <Button type="submit" size="compact-sm" className="self-end" loading={save.isPending}>
          {tc("save")}
        </Button>
      )}
    </form>
  );
}
