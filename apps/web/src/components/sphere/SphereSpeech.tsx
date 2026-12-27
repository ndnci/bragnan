"use client";

import { Button, CloseButton } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";

/** Something the sphere has to tell, in its own words, with what to do about it. */
export interface Speech {
  /** Changes when what is said changes: a message hidden by the person stays hidden until then. */
  id: string;
  text: string;
  /** The colour of its edge, matching the sphere: `danger` (it cannot work), `warn` (it waits for you). */
  tone: "danger" | "warn" | "accent";
  action?: { label: string; onClick: () => void };
  /** The other answer, when what it says is a question. */
  other?: { label: string; onClick: () => void };
  /** Whether the person may hide it (the sphere keeps its colour). */
  dismissible?: boolean;
}

/**
 * A speech bubble beside the sphere, as if it spoke: one message at a time, the most important of
 * those given (they come in order). Beside the sphere on wide screens, under it on narrow ones;
 * hidden while the menu is open, still when motion is reduced.
 */
export function SphereSpeech({
  messages,
  hidden = false,
  inline = false,
}: {
  messages: Speech[];
  hidden?: boolean;
  /** In the page: there is no sphere. */
  inline?: boolean;
}) {
  const t = useTranslations("presence.speech");
  const [dismissed, setDismissed] = useState<string[]>([]);
  const speech = hidden ? undefined : messages.find((m) => !dismissed.includes(m.id));
  return (
    // Present even when silent, so that a new message is announced.
    <div role="status" aria-live="polite" aria-label={t("label")} className="contents">
      {speech && (
        <div
          key={speech.id}
          className="speech"
          data-tone={speech.tone}
          data-inline={inline || undefined}
          data-apart={inline || undefined}
          data-testid="sphere-speech"
        >
          <p className="m-0 text-[13.5px] leading-snug">{speech.text}</p>
          {(speech.action || speech.dismissible) && (
            <div className="mt-2.5 flex flex-wrap items-center gap-2">
              {speech.action && (
                <Button
                  size="compact-sm"
                  radius="xl"
                  color={speech.tone === "danger" ? "red" : speech.tone === "warn" ? "yellow" : "accent"}
                  variant="light"
                  onClick={speech.action.onClick}
                >
                  {speech.action.label}
                </Button>
              )}
              {speech.other && (
                <Button
                  size="compact-sm"
                  radius="xl"
                  color="gray"
                  variant="subtle"
                  onClick={speech.other.onClick}
                >
                  {speech.other.label}
                </Button>
              )}
              {speech.dismissible && (
                <CloseButton
                  size="sm"
                  className="ms-auto"
                  aria-label={t("dismiss")}
                  onClick={() => setDismissed((d) => [...d, speech.id])}
                />
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
