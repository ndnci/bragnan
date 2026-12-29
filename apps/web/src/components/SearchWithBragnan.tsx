"use client";

import { Spotlight } from "@mantine/spotlight";
import { IconArrowRight, IconSparkles } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { foundPlaces } from "@/lib/requests";
import { routeOf } from "@/lib/routes";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { AskProgress } from "./AskProgress";

/** The last line of the search, always in sight: Bragnan looks for what the person describes, whatever it is called. */
export function AskBragnan({
  words,
  ready,
  asking,
  onAsk,
  onDescribe,
}: {
  words: string;
  /** Whether a model is connected. */
  ready: boolean;
  asking: boolean;
  onAsk: () => void;
  /** Nothing is written yet: the field waits for the words. */
  onDescribe: () => void;
}) {
  const t = useTranslations("search.ask");
  return (
    <Spotlight.Action
      data-testid="search-ask"
      className="search-ask"
      label={words ? t("words", { words }) : t("label")}
      description={ready ? t("about") : t("off")}
      leftSection={<IconSparkles size={20} stroke={1.6} aria-hidden="true" />}
      closeSpotlightOnTrigger={false}
      disabled={!ready || asking}
      data-reason-shown
      onClick={words ? onAsk : onDescribe}
    />
  );
}

/** What Bragnan found, as results like the others. */
export function FoundByBragnan({ id }: { id: string }) {
  const t = useTranslations("search.ask");
  const go = useUi((s) => s.go);
  const run = useRunStream(id);
  const over = isTerminal(run.phase);
  const { found, rest } = foundPlaces(run.text);
  return (
    <Spotlight.ActionsGroup label={t("found")} aria-busy={!over}>
      <div className="px-3 py-2 empty:hidden">
        <AskProgress id={id} run={run} working={t("working")} />
        {run.phase === "succeeded" && found.length === 0 && (
          <p className="m-0 text-sm text-muted" dir="auto">
            {rest || t("none")}
          </p>
        )}
      </div>
      {found.map((f) => (
        <Spotlight.Action
          key={f.to}
          label={f.title}
          description={f.why}
          leftSection={<IconArrowRight size={20} stroke={1.6} aria-hidden="true" />}
          onClick={() => {
            const route = routeOf(f.to);
            if (route) go(route);
          }}
        />
      ))}
    </Spotlight.ActionsGroup>
  );
}
