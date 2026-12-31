"use client";

import { unwrap } from "@bragnan/sdk";
import { Button, Tooltip } from "@mantine/core";
import { IconExternalLink, IconFileText, IconLanguage, IconListCheck, type Icon } from "@tabler/icons-react";
import { useMutation } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useState, type ReactNode } from "react";
import { AskProgress } from "@/components/AskProgress";
import { DisabledReason } from "@/components/Explain";
import { FormModal } from "@/components/FormModal";
import { api, useAgentReady, type Release } from "@/lib/api";
import { keepNotes, keptNotes, type NotesAs } from "@/lib/notesKept";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { itemsOf } from "@/lib/releaseNotes";
import { usePhone } from "@/lib/screen";
import { useNotify } from "../ui";
import { PicturedNotes } from "./PicturedNotes";

const WAYS: Record<NotesAs, Icon> = { translation: IconLanguage, summary: IconListCheck };

/** What a version changes, in a window of its own, translated or summed up there by the assistant when asked. */
export function ReleaseReader({
  release,
  about,
  onClose,
}: {
  /** None: the window is closed. */
  release: Release | null;
  /** What it is here, beside the buttons. */
  about?: ReactNode;
  onClose: () => void;
}) {
  const t = useTranslations("updates");
  return (
    <FormModal
      opened={release !== null}
      onClose={onClose}
      title={release && t("whatsNew", { version: release.version })}
      size="lg"
    >
      {release && <Notes key={release.version} release={release} about={about} />}
    </FormModal>
  );
}

function Notes({ release, about }: { release: Release; about?: ReactNode }) {
  const t = useTranslations("updates");
  const locale = useLocale();
  const notify = useNotify();
  const agent = useAgentReady();
  const { version, notes: all, pictures } = release;
  const written = all[locale] ?? all.en ?? Object.values(all)[0];
  const [shown, setShown] = useState<NotesAs | null>(null);
  /** The requests made in this window, by what they are for. */
  const [asked, setAsked] = useState<Partial<Record<NotesAs, string>>>({});
  const ask = useMutation({
    mutationFn: (wanted: NotesAs) =>
      unwrap(api.POST("/api/v1/admin/updates/notes", { body: { version, wanted } })),
    onSuccess: ({ run }, wanted) => {
      setAsked((a) => ({ ...a, [wanted]: run.id }));
      setShown(wanted);
    },
    onError: notify.error,
  });
  const missing = !agent.loading && !agent.ready;
  const kept = shown && keptNotes(version, shown, locale);
  const run = shown && asked[shown];
  // Nothing to translate for who reads the language they are written in.
  const ways = (["translation", "summary"] as const).filter((w) => w === "summary" || !all[locale]);

  const items = itemsOf(written ?? "");
  // A summary has points of its own: the pictures come after it.
  const places = shown === "summary" ? null : items;

  if (!written) return <p className="m-0 text-sm text-muted">{t("noNotes")}</p>;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2 text-sm text-muted">{about}</div>
        <div className="flex shrink-0 items-center gap-2">
          {shown && <Way icon={IconFileText} label={t("notes.original")} onClick={() => setShown(null)} />}
          {ways
            .filter((w) => w !== shown)
            .map((w) => (
              <Way
                key={w}
                icon={WAYS[w]}
                label={t(`notes.${w}`)}
                hint={t(`notes.${w}About`)}
                reason={missing ? t("notes.noModel") : null}
                loading={ask.isPending && ask.variables === w}
                onClick={() => (keptNotes(version, w, locale) || asked[w] ? setShown(w) : ask.mutate(w))}
              />
            ))}
        </div>
      </div>
      {!shown ? (
        <PicturedNotes notes={written} pictures={pictures} place={items} />
      ) : kept ? (
        <Read text={kept} pictures={pictures} place={places} />
      ) : (
        run && (
          <Asked
            key={run}
            id={run}
            working={t(`notes.${shown}Working`)}
            failed={t("notes.failed")}
            pictures={pictures}
            place={places}
            onDone={(text) => keepNotes(version, shown, locale, text)}
            onAgain={() => ask.mutate(shown)}
          />
        )
      )}
      {release.url && (
        <Button
          component="a"
          href={release.url}
          target="_blank"
          rel="noopener noreferrer"
          size="xs"
          variant="default"
          className="self-start"
          rightSection={<IconExternalLink size={14} />}
        >
          {t("fullNotes")}
        </Button>
      )}
    </div>
  );
}

interface Shows {
  pictures: Release["pictures"];
  /** How many items the notes these pictures were made for have; null when the text has others. */
  place: number | null;
}

/** What the assistant wrote, said to be its own words. */
function Read({ text, pictures, place }: { text: string } & Shows) {
  const t = useTranslations("updates.notes");
  return (
    <>
      <div data-testid="notes-asked">
        <PicturedNotes notes={text} pictures={pictures} place={place} />
      </div>
      <p className="m-0 text-xs text-muted">{t("byBragnan")}</p>
    </>
  );
}

/** The answer as it comes, in the place of the notes. */
function Asked({
  id,
  working,
  failed,
  onDone,
  onAgain,
  ...shows
}: {
  id: string;
  working: string;
  failed: string;
  onDone: (text: string) => void;
  onAgain: () => void;
} & Shows) {
  const t = useTranslations("common");
  const run = useRunStream(id, { quiet: true });
  const over = isTerminal(run.phase);
  const done = run.phase === "succeeded" && run.text.trim();
  useEffect(() => {
    if (done) onDone(done);
    // Once, when it is complete.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [done]);
  return (
    <div className="flex flex-col gap-3" aria-busy={!over}>
      <AskProgress id={id} run={run} working={working} failed={failed} stopped={null} />
      {/* The pictures come with the last word: before it, their items are not all there. */}
      {run.text.trim() && <Read text={run.text} {...shows} pictures={done ? shows.pictures : []} />}
      {over && !done && (
        <Button size="xs" variant="default" className="self-start" onClick={onAgain}>
          {t("retry")}
        </Button>
      )}
    </div>
  );
}

/** Its words on a wide screen, its icon and a tooltip on a phone. */
function Way({
  icon: Drawn,
  label,
  hint,
  reason = null,
  loading,
  onClick,
}: {
  icon: Icon;
  label: string;
  hint?: string;
  reason?: string | null;
  loading?: boolean;
  onClick: () => void;
}) {
  const phone = usePhone();
  return (
    <DisabledReason reason={reason}>
      <Tooltip
        label={phone ? label : hint}
        disabled={Boolean(reason) || (!phone && !hint)}
        multiline
        maw={280}
      >
        <Button
          size="xs"
          variant="default"
          px={phone ? 8 : undefined}
          leftSection={phone ? undefined : <Drawn size={14} aria-hidden="true" />}
          aria-label={label}
          loading={loading}
          disabled={Boolean(reason)}
          onClick={onClick}
        >
          {phone ? <Drawn size={16} aria-hidden="true" /> : label}
        </Button>
      </Tooltip>
    </DisabledReason>
  );
}
